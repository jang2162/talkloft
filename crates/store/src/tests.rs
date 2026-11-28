use std::collections::BTreeSet;

use rusqlite::params;

use crate::schema::MIGRATIONS;
use crate::*;

// 설계 문서에서 옮긴 열 목록. 스키마를 바꿀 때 문서를 먼저 고치고 이 목록을 문서에 맞춘다.
// 동기화 열(device_id·created_at·updated_at·deleted_at)은 규칙 14(implementation-guide.md)가
// 모든 행에 요구한다.

/// storage.md 「`device`」(id, name, created_at) + 규칙 14.
const DEVICE_COLUMNS: &[&str] = &[
    "id",
    "name",
    "created_at",
    "device_id",
    "updated_at",
    "deleted_at",
];

/// storage.md 「`utterance`」 표 + playground.md 「저장소 변경 (D-10 확장)」 표.
const UTTERANCE_COLUMNS: &[&str] = &[
    // storage.md
    "id",
    "device_id",
    "created_at",
    "updated_at",
    "deleted_at",
    "app_id",
    "profile_id",
    "language",
    "raw_text",
    "replaced_text",
    "final_text",
    "status",
    "stt_provider",
    "stt_model",
    "llm_provider",
    "llm_model",
    "llm_skipped_reason",
    "input_device",
    "mode",
    "selected_text",
    "selected_text_len",
    "selected_text_hash",
    "selection_source",
    "selection_editable",
    "output_mode",
    "preview_ms",
    "preview_edit_count",
    "audio_ms",
    "latency_ms",
    "stt_tail_ms",
    "llm_ms",
    "chunk_count",
    "llm_input_tokens",
    "llm_output_tokens",
    "chunks_json",
    // playground.md
    "stt_params_json",
    "dictionary_hits_json",
    "llm_attempts_json",
    "prompt_version_id",
    "fewshot_ids",
    "llm_params_json",
    "llm_raw_output",
    "guard_json",
    "tone_shift",
    "ending_changes",
    "audio_path",
];

/// storage.md 「`correction`」.
const CORRECTION_COLUMNS: &[&str] = &[
    "id",
    "utterance_id",
    "device_id",
    "created_at",
    "updated_at",
    "deleted_at",
    "corrected_text",
    "source",
    "edit_ops_json",
    "use_as_example",
];

/// playground.md 「저장소 변경」 `prompt_version` 행 + 규칙 14.
const PROMPT_VERSION_COLUMNS: &[&str] = &[
    "id",
    "created_at",
    "base_version",
    "system_text",
    "layers_json",
    "source",
    "device_id",
    "updated_at",
    "deleted_at",
];

/// playground.md 「저장소 변경」 `prompt_proposal` 행 + 규칙 14.
const PROMPT_PROPOSAL_COLUMNS: &[&str] = &[
    "id",
    "created_at",
    "patch_json",
    "preview_json",
    "status",
    "device_id",
    "updated_at",
    "deleted_at",
];

/// NOT NULL 이어야 하는 열. 나머지는 모두 NULL 허용이어야 한다(후속 단계 열 포함).
const REQUIRED: &[(&str, &[&str])] = &[
    (
        "device",
        &["id", "device_id", "created_at", "updated_at", "name"],
    ),
    (
        "utterance",
        &["id", "device_id", "created_at", "updated_at", "status"],
    ),
    (
        "correction",
        &[
            "id",
            "utterance_id",
            "device_id",
            "created_at",
            "updated_at",
            "corrected_text",
            "source",
            "use_as_example",
        ],
    ),
    (
        "prompt_version",
        &[
            "id",
            "device_id",
            "created_at",
            "updated_at",
            "base_version",
            "system_text",
            "layers_json",
            "source",
        ],
    ),
    (
        "prompt_proposal",
        &[
            "id",
            "device_id",
            "created_at",
            "updated_at",
            "patch_json",
            "status",
        ],
    ),
];

const CANARY: &str = "카나리아-canary-7f3a 받아쓴 문장";

struct ColumnInfo {
    name: String,
    not_null: bool,
}

fn table_info(store: &Store, table: &str) -> Vec<ColumnInfo> {
    let mut stmt = store
        .conn
        .prepare("SELECT name, \"notnull\" FROM pragma_table_info(?1)")
        .unwrap();
    stmt.query_map([table], |row| {
        Ok(ColumnInfo {
            name: row.get(0)?,
            not_null: row.get(1)?,
        })
    })
    .unwrap()
    .map(|r| r.unwrap())
    .collect()
}

fn design_tables() -> [(&'static str, &'static [&'static str]); 5] {
    [
        ("device", DEVICE_COLUMNS),
        ("utterance", UTTERANCE_COLUMNS),
        ("correction", CORRECTION_COLUMNS),
        ("prompt_version", PROMPT_VERSION_COLUMNS),
        ("prompt_proposal", PROMPT_PROPOSAL_COLUMNS),
    ]
}

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn store_with_device() -> (Store, Device) {
    let store = store();
    let device = store.register_device("test-host").unwrap();
    (store, device)
}

fn text(label: &str) -> SensitiveText {
    SensitiveText::new(format!("{CANARY} {label}"))
}

fn prompt_version(store: &Store, device: &Device, hash: &str) -> PromptVersion {
    store
        .save_prompt_version(&NewPromptVersion {
            id: PromptVersionId::new(hash),
            device_id: device.id,
            base_version: "cleanup-v1".into(),
            system_text: text("system"),
            layers_json: text("layers"),
            source: PromptVersionSource::UserEdit,
        })
        .unwrap()
}

/// 모든 열을 채운 발화. 값이 서로 달라야 열이 뒤바뀐 것도 잡힌다.
fn full_fields(prompt_version_id: PromptVersionId) -> UtteranceFields {
    UtteranceFields {
        app_id: Some("com.googlecode.iterm2".into()),
        profile_id: Some("terminal".into()),
        language: Some("ko".into()),
        raw_text: Some(text("raw")),
        replaced_text: Some(text("replaced")),
        final_text: Some(text("final")),
        status: UtteranceStatus::InsertUnconfirmed,
        stt_provider: Some("transcribe_cpp".into()),
        stt_model: Some("whisper-small".into()),
        llm_provider: Some("anthropic".into()),
        llm_model: Some("claude-haiku".into()),
        llm_skipped_reason: Some("fallback_timeout".into()),
        input_device: Some("MacBook Pro Microphone".into()),
        mode: Some(UtteranceMode::DictateWithContext),
        selected_text: Some(text("selected")),
        selected_text_len: Some(11),
        selected_text_hash: Some("sha256:abc".into()),
        selection_source: Some(SelectionSource::CopyFallback),
        selection_editable: Some(false),
        output_mode: Some(OutputMode::Preview),
        preview_ms: Some(1_200),
        preview_edit_count: Some(2),
        audio_ms: Some(3_400),
        latency_ms: Some(900),
        stt_tail_ms: Some(310),
        llm_ms: Some(480),
        chunk_count: Some(3),
        llm_input_tokens: Some(512),
        llm_output_tokens: Some(64),
        chunks_json: Some(text("chunks")),
        stt_params_json: Some(r#"{"language":"ko"}"#.into()),
        dictionary_hits_json: Some(text("hits")),
        // 제공자 오류 본문이 섞일 수 있어 내용 보호 대상이다. `.into()` 라 열 형식을 `String` 으로
        // 되돌려도 컴파일되고, 그러면 `debug_output_never_contains_text` 가 실패한다.
        llm_attempts_json: Some(format!("{CANARY} attempts").into()),
        prompt_version_id: Some(prompt_version_id),
        fewshot_ids: Some(r#"["ex-1"]"#.into()),
        llm_params_json: Some(r#"{"temperature":0}"#.into()),
        llm_raw_output: Some(text("llm raw")),
        guard_json: Some(text("guard")),
        tone_shift: Some("haeyo→hapsyo".into()),
        ending_changes: Some(1),
        audio_path: Some("audio/recent/01.wav".into()),
    }
}

fn insert(store: &Store, device: &Device, fields: UtteranceFields) -> Utterance {
    store
        .insert_utterance(&NewUtterance {
            id: UtteranceId::new(),
            device_id: device.id,
            fields,
        })
        .unwrap()
}

fn correct(store: &Store, device: &Device, utterance: &Utterance, label: &str) -> Correction {
    store
        .add_correction(&NewCorrection {
            utterance_id: utterance.id,
            device_id: device.id,
            corrected_text: text(label),
            source: CorrectionSource::HistoryEdit,
            edit_ops_json: None,
            use_as_example: false,
        })
        .unwrap()
}

/// 한 행에서 NULL 인 열 이름.
fn null_columns(store: &Store, table: &str, id: &str) -> BTreeSet<String> {
    table_info(store, table)
        .into_iter()
        .filter(|c| {
            let sql = format!("SELECT \"{}\" IS NULL FROM {table} WHERE id = ?1", c.name);
            store
                .conn
                .query_row(&sql, [id], |r| r.get::<_, bool>(0))
                .unwrap()
        })
        .map(|c| c.name)
        .collect()
}

fn nullable_columns(store: &Store, table: &str) -> BTreeSet<String> {
    table_info(store, table)
        .into_iter()
        .filter(|c| !c.not_null)
        .map(|c| c.name)
        .collect()
}

// --- 마이그레이션과 스키마 ---

#[test]
fn migrations_are_valid() {
    MIGRATIONS.validate().unwrap();
}

#[test]
fn migration_sets_user_version() {
    let store = store();
    let user_version: u32 = store
        .conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(user_version, SCHEMA_VERSION);
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
}

#[test]
fn schema_matches_design_columns() {
    let store = store();
    for (table, design) in design_tables() {
        let actual: Vec<String> = table_info(&store, table)
            .into_iter()
            .map(|c| c.name)
            .collect();
        let design_set: BTreeSet<&str> = design.iter().copied().collect();
        let actual_set: BTreeSet<&str> = actual.iter().map(String::as_str).collect();
        assert_eq!(
            design_set.len(),
            design.len(),
            "{table}: duplicate in design list"
        );
        assert_eq!(
            actual_set, design_set,
            "{table}: columns differ from design"
        );
        assert_eq!(actual.len(), design.len(), "{table}: column count");
    }
}

#[test]
fn design_column_counts() {
    // 보고서의 「설계에서 모은 열 수」와 같은 값이다.
    let counts: Vec<(&str, usize)> = design_tables()
        .iter()
        .map(|(t, cols)| (*t, cols.len()))
        .collect();
    assert_eq!(
        counts,
        [
            ("device", 6),
            ("utterance", 46),
            ("correction", 10),
            ("prompt_version", 9),
            ("prompt_proposal", 8),
        ]
    );
}

#[test]
fn only_required_columns_are_not_null() {
    let store = store();
    for (table, required) in REQUIRED {
        let not_null: BTreeSet<String> = table_info(&store, table)
            .into_iter()
            .filter(|c| c.not_null)
            .map(|c| c.name)
            .collect();
        let expected: BTreeSet<String> = required.iter().map(|s| s.to_string()).collect();
        assert_eq!(not_null, expected, "{table}: NOT NULL columns");
    }
}

#[test]
fn every_table_has_sync_columns() {
    let store = store();
    for (table, _) in design_tables() {
        let cols: BTreeSet<String> = table_info(&store, table)
            .into_iter()
            .map(|c| c.name)
            .collect();
        for sync in ["id", "device_id", "created_at", "updated_at", "deleted_at"] {
            assert!(cols.contains(sync), "{table} lacks {sync}");
        }
    }
}

#[test]
fn file_store_uses_wal_and_reopens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("talkloft.db");
    let device_id = {
        let store = Store::open(&path).unwrap();
        let mode: String = store
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        store.register_device("host").unwrap().id
    };
    // 두 번째 열기는 마이그레이션을 다시 돌리지 않고 기존 행을 그대로 읽는다.
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    assert!(store.get_device(&device_id).unwrap().is_some());
}

#[test]
fn foreign_keys_are_enforced() {
    let (store, device) = store_with_device();
    let result = store.add_correction(&NewCorrection {
        utterance_id: UtteranceId::new(),
        device_id: device.id,
        corrected_text: text("orphan"),
        source: CorrectionSource::FixLast,
        edit_ops_json: None,
        use_as_example: false,
    });
    assert!(matches!(result, Err(Error::Sqlite(_))), "{result:?}");
}

// --- 왕복 ---

#[test]
fn device_round_trip() {
    let (store, device) = store_with_device();
    assert_eq!(device.device_id, device.id);
    assert_eq!(device.name, "test-host");
    assert_eq!(device.created_at, device.updated_at);
    assert_eq!(device.deleted_at, None);
    assert_eq!(store.get_device(&device.id).unwrap(), Some(device.clone()));
    assert_eq!(
        null_columns(&store, "device", &device.id.to_string()),
        BTreeSet::from(["deleted_at".to_string()])
    );
}

#[test]
fn utterance_round_trip_all_columns_filled() {
    let (store, device) = store_with_device();
    let pv = prompt_version(&store, &device, "sha256:pv1");
    let inserted = insert(&store, &device, full_fields(pv.id));
    assert_eq!(
        store.get_utterance(&inserted.id).unwrap(),
        Some(inserted.clone())
    );
    // deleted_at 말고는 DB에 NULL 인 열이 없어야 픽스처가 모든 열을 채운 것이다.
    assert_eq!(
        null_columns(&store, "utterance", &inserted.id.to_string()),
        BTreeSet::from(["deleted_at".to_string()])
    );
}

#[test]
fn utterance_round_trip_nullable_columns_null() {
    let (store, device) = store_with_device();
    let inserted = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Cancelled),
    );
    assert_eq!(
        store.get_utterance(&inserted.id).unwrap(),
        Some(inserted.clone())
    );
    assert_eq!(
        null_columns(&store, "utterance", &inserted.id.to_string()),
        nullable_columns(&store, "utterance")
    );
}

#[test]
fn utterance_round_trip_every_enum_value() {
    let (store, device) = store_with_device();
    for &status in UtteranceStatus::ALL {
        let mut fields = UtteranceFields::new(status);
        fields.mode = Some(UtteranceMode::ALL[status as usize % UtteranceMode::ALL.len()]);
        let u = insert(&store, &device, fields);
        assert_eq!(store.get_utterance(&u.id).unwrap(), Some(u));
    }
    for &mode in UtteranceMode::ALL {
        for &source in SelectionSource::ALL {
            for &output in OutputMode::ALL {
                let mut fields = UtteranceFields::new(UtteranceStatus::Inserted);
                fields.mode = Some(mode);
                fields.selection_source = Some(source);
                fields.output_mode = Some(output);
                fields.selection_editable = Some(true);
                let u = insert(&store, &device, fields);
                assert_eq!(store.get_utterance(&u.id).unwrap(), Some(u));
            }
        }
    }
}

/// 결정 6: 무음 발화는 `empty` 로 남는다. 열에 CHECK 가 없어 마이그레이션 없이 옛 DB 에도 쓰인다.
#[test]
fn empty_status_is_stored_as_empty() {
    let (store, device) = store_with_device();
    assert_eq!(UtteranceStatus::Empty.as_str(), "empty");
    assert_eq!(
        "empty".parse::<UtteranceStatus>().ok(),
        Some(UtteranceStatus::Empty)
    );
    let u = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Empty),
    );
    let status: String = store
        .conn
        .query_row(
            "SELECT status FROM utterance WHERE id = ?1",
            [u.id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(status, "empty");
    assert_eq!(store.get_utterance(&u.id).unwrap(), Some(u));
}

#[test]
fn correction_round_trip() {
    let (store, device) = store_with_device();
    let u = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );

    let full = store
        .add_correction(&NewCorrection {
            utterance_id: u.id,
            device_id: device.id,
            corrected_text: text("corrected"),
            source: CorrectionSource::PreviewEdit,
            edit_ops_json: Some(text("ops")),
            use_as_example: true,
        })
        .unwrap();
    assert_eq!(full.created_at, full.updated_at);
    assert_eq!(store.latest_correction(&u.id).unwrap(), Some(full.clone()));
    assert_eq!(
        null_columns(&store, "correction", &full.id.to_string()),
        BTreeSet::from(["deleted_at".to_string()])
    );

    let sparse = correct(&store, &device, &u, "sparse");
    assert_eq!(
        store.latest_correction(&u.id).unwrap(),
        Some(sparse.clone())
    );
    assert_eq!(
        null_columns(&store, "correction", &sparse.id.to_string()),
        nullable_columns(&store, "correction")
    );

    for &source in CorrectionSource::ALL {
        let c = store
            .add_correction(&NewCorrection {
                utterance_id: u.id,
                device_id: device.id,
                corrected_text: text("each"),
                source,
                edit_ops_json: None,
                use_as_example: false,
            })
            .unwrap();
        assert_eq!(store.latest_correction(&u.id).unwrap(), Some(c));
    }
}

#[test]
fn prompt_version_round_trip() {
    let (store, device) = store_with_device();
    for (i, &source) in PromptVersionSource::ALL.iter().enumerate() {
        let new = NewPromptVersion {
            id: PromptVersionId::new(format!("sha256:{i}")),
            device_id: device.id,
            base_version: format!("cleanup-v{i}"),
            system_text: text("system"),
            layers_json: text("layers"),
            source,
        };
        let saved = store.save_prompt_version(&new).unwrap();
        assert_eq!(saved.id, new.id);
        assert_eq!(saved.source, source);
        assert_eq!(
            store.get_prompt_version(&new.id).unwrap(),
            Some(saved.clone())
        );
        assert_eq!(
            null_columns(&store, "prompt_version", saved.id.as_str()),
            BTreeSet::from(["deleted_at".to_string()])
        );
    }
    assert_eq!(
        nullable_columns(&store, "prompt_version"),
        BTreeSet::from(["deleted_at".to_string()])
    );
}

#[test]
fn prompt_version_is_stored_once_per_hash() {
    let (store, device) = store_with_device();
    let first = prompt_version(&store, &device, "sha256:same");
    let again = store
        .save_prompt_version(&NewPromptVersion {
            id: PromptVersionId::new("sha256:same"),
            device_id: device.id,
            base_version: "other".into(),
            system_text: text("other"),
            layers_json: text("other"),
            source: PromptVersionSource::Rollback,
        })
        .unwrap();
    assert_eq!(again, first);
    let rows: i64 = store
        .conn
        .query_row("SELECT count(*) FROM prompt_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn prompt_proposal_round_trip() {
    let (store, device) = store_with_device();
    for &status in ProposalStatus::ALL {
        for preview in [None, Some(text("preview"))] {
            let saved = store
                .insert_prompt_proposal(&NewPromptProposal {
                    device_id: device.id,
                    patch_json: text("patch"),
                    preview_json: preview.clone(),
                    status,
                })
                .unwrap();
            assert_eq!(saved.preview_json, preview);
            assert_eq!(
                store.get_prompt_proposal(&saved.id).unwrap(),
                Some(saved.clone())
            );
            let expected_null = if preview.is_some() {
                BTreeSet::from(["deleted_at".to_string()])
            } else {
                nullable_columns(&store, "prompt_proposal")
            };
            assert_eq!(
                null_columns(&store, "prompt_proposal", &saved.id.to_string()),
                expected_null
            );
        }
    }
}

// --- 목록·톰스톤·최신 수정 ---

#[test]
fn recent_utterances_are_newest_first_and_limited() {
    let (store, device) = store_with_device();
    let ids: Vec<UtteranceId> = (0..5)
        .map(|_| {
            insert(
                &store,
                &device,
                UtteranceFields::new(UtteranceStatus::Inserted),
            )
            .id
        })
        .collect();
    let recent: Vec<UtteranceId> = store
        .recent_utterances(3)
        .unwrap()
        .into_iter()
        .map(|u| u.id)
        .collect();
    assert_eq!(recent, [ids[4], ids[3], ids[2]]);
    assert_eq!(store.recent_utterances(100).unwrap().len(), 5);
}

#[test]
fn utterance_status_changes_only_from_the_expected_status() {
    let (store, device) = store_with_device();
    let u = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::InsertUnconfirmed),
    );
    let (from, to) = (
        UtteranceStatus::InsertUnconfirmed,
        UtteranceStatus::Inserted,
    );
    assert!(store.update_utterance_status(&u.id, from, to).unwrap());
    let after = store.get_utterance(&u.id).unwrap().unwrap();
    assert_eq!(after.fields.status, UtteranceStatus::Inserted);
    assert!(after.updated_at >= u.updated_at);
    assert_eq!(after.fields.final_text, u.fields.final_text);
    // 같은 알림이 다시 와도, 다른 상태에서 오는 것으로 적어도 바꾸지 않는다.
    assert!(!store.update_utterance_status(&u.id, from, to).unwrap());
    assert!(
        !store
            .update_utterance_status(&u.id, UtteranceStatus::Failed, UtteranceStatus::Cancelled)
            .unwrap()
    );
    assert_eq!(
        store.get_utterance(&u.id).unwrap().unwrap().fields.status,
        UtteranceStatus::Inserted
    );
    // 없는 행, 지운 행.
    assert!(
        !store
            .update_utterance_status(&UtteranceId::new(), from, to)
            .unwrap()
    );
    let gone = insert(&store, &device, UtteranceFields::new(from));
    assert!(store.delete_utterance(&gone.id).unwrap());
    assert!(!store.update_utterance_status(&gone.id, from, to).unwrap());
}

#[test]
fn preview_result_changes_status_and_preview_columns_from_the_expected_status() {
    let (store, device) = store_with_device();
    let u = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::InsertUnconfirmed),
    );
    let (from, to) = (
        UtteranceStatus::InsertUnconfirmed,
        UtteranceStatus::Cancelled,
    );
    assert!(
        store
            .update_utterance_preview(&u.id, from, to, 1200, 2)
            .unwrap()
    );
    let after = store.get_utterance(&u.id).unwrap().unwrap();
    assert_eq!(after.fields.status, UtteranceStatus::Cancelled);
    assert_eq!(after.fields.preview_ms, Some(1200));
    assert_eq!(after.fields.preview_edit_count, Some(2));
    assert!(after.updated_at > u.updated_at);
    assert_eq!(after.fields.final_text, u.fields.final_text);
    // 이미 바뀐 행에는 다시 쓰지 않는다.
    assert!(
        !store
            .update_utterance_preview(&u.id, from, to, 5, 5)
            .unwrap()
    );
    assert_eq!(
        store
            .get_utterance(&u.id)
            .unwrap()
            .unwrap()
            .fields
            .preview_ms,
        Some(1200)
    );
    let gone = insert(&store, &device, UtteranceFields::new(from));
    assert!(store.delete_utterance(&gone.id).unwrap());
    assert!(
        !store
            .update_utterance_preview(&gone.id, from, to, 1, 0)
            .unwrap()
    );
}

#[test]
fn tombstoned_utterance_leaves_list_but_row_stays() {
    let (store, device) = store_with_device();
    let keep = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );
    let gone = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );

    assert!(store.delete_utterance(&gone.id).unwrap());
    let listed: Vec<UtteranceId> = store
        .recent_utterances(10)
        .unwrap()
        .into_iter()
        .map(|u| u.id)
        .collect();
    assert_eq!(listed, [keep.id]);
    assert_eq!(store.get_utterance(&gone.id).unwrap(), None);

    let (rows, deleted_at, updated_at): (i64, Option<i64>, i64) = store
        .conn
        .query_row(
            "SELECT (SELECT count(*) FROM utterance), deleted_at, updated_at \
             FROM utterance WHERE id = ?1",
            [gone.id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(rows, 2);
    let deleted_at = deleted_at.expect("tombstone sets deleted_at");
    assert!(deleted_at >= gone.created_at.0);
    assert_eq!(updated_at, deleted_at);

    // 이미 지운 행을 다시 지워도 톰스톤 시각이 바뀌지 않는다.
    assert!(!store.delete_utterance(&gone.id).unwrap());
    assert!(!store.delete_utterance(&UtteranceId::new()).unwrap());
}

#[test]
fn latest_correction_is_the_most_recent_row() {
    let (store, device) = store_with_device();
    let u = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );
    assert_eq!(store.latest_correction(&u.id).unwrap(), None);

    // 같은 밀리초 안에 여러 번 써도 순서가 뒤집히지 않아야 한다.
    let made: Vec<Correction> = (0..20)
        .map(|i| correct(&store, &device, &u, &format!("v{i}")))
        .collect();
    assert_eq!(
        store.latest_correction(&u.id).unwrap().as_ref(),
        made.last()
    );

    // 수정은 추가 전용이라 이전 행도 남아 있다.
    let rows: i64 = store
        .conn
        .query_row(
            "SELECT count(*) FROM correction WHERE utterance_id = ?1",
            [u.id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rows, 20);

    // 최신 수정을 톰스톤으로 지우면 그 앞 수정이 유효하다.
    assert!(store.delete_correction(&made[19].id).unwrap());
    assert_eq!(
        store.latest_correction(&u.id).unwrap().as_ref(),
        Some(&made[18])
    );
}

#[test]
fn corrections_of_other_utterances_do_not_mix() {
    let (store, device) = store_with_device();
    let a = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );
    let b = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );
    let ca = correct(&store, &device, &a, "a");
    let _cb = correct(&store, &device, &b, "b");
    assert_eq!(store.latest_correction(&a.id).unwrap(), Some(ca));
}

// --- 내용 보호 ---

#[test]
fn debug_output_never_contains_text() {
    let (store, device) = store_with_device();
    let pv = prompt_version(&store, &device, "sha256:debug");
    let u = insert(&store, &device, full_fields(pv.id.clone()));
    let c = store
        .add_correction(&NewCorrection {
            utterance_id: u.id,
            device_id: device.id,
            corrected_text: text("corrected"),
            source: CorrectionSource::PreviewEdit,
            edit_ops_json: Some(text("ops")),
            use_as_example: true,
        })
        .unwrap();
    let p = store
        .insert_prompt_proposal(&NewPromptProposal {
            device_id: device.id,
            patch_json: text("patch"),
            preview_json: Some(text("preview")),
            status: ProposalStatus::Open,
        })
        .unwrap();

    let dumps = [
        format!("{u:?}"),
        format!("{u:#?}"),
        format!("{c:?}"),
        format!("{pv:?}"),
        format!("{p:?}"),
        format!("{}", text("display")),
    ];
    for dump in dumps {
        assert!(!dump.contains("canary"), "{dump}");
        assert!(dump.contains("<redacted len="), "{dump}");
    }
}

#[test]
fn sensitive_text_reports_length_in_chars() {
    let t = SensitiveText::new("받아쓴 말");
    assert_eq!(format!("{t:?}"), "<redacted len=5>");
    assert_eq!(t.expose(), "받아쓴 말");
}

#[test]
fn unknown_status_in_db_is_an_error_not_a_panic() {
    let (store, device) = store_with_device();
    let u = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );
    store
        .conn
        .execute(
            "UPDATE utterance SET status = 'from_newer_app' WHERE id = ?1",
            [u.id.to_string()],
        )
        .unwrap();
    let err = store.get_utterance(&u.id).unwrap_err();
    assert!(err.to_string().contains("from_newer_app"), "{err}");
}

#[test]
fn store_can_move_to_a_blocking_thread() {
    // core 는 Store 를 spawn_blocking 작업으로 옮긴다(workspace.md 「공통 규칙」).
    fn assert_send<T: Send>() {}
    assert_send::<Store>();
}

#[test]
fn latest_correction_follows_time_then_id_not_insert_order() {
    // 2단계 동기화로 다른 기기의 수정이 늦게 들어와도 모든 기기가 같은 행을 최신으로 고른다.
    let (store, device) = store_with_device();
    let u = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );
    let raw_insert = |id: &str, created_at: i64| {
        store
            .conn
            .execute(
                "INSERT INTO correction (id, utterance_id, device_id, created_at, updated_at, \
                 corrected_text, source) VALUES (?1, ?2, ?3, ?4, ?4, 'x', 'history_edit')",
                rusqlite::params![id, u.id, device.id, created_at],
            )
            .unwrap();
    };
    // 같은 시각이면 ID가 큰 것, 시각이 다르면 늦은 것. 둘 다 먼저 넣은 쪽이 이겨야 한다.
    raw_insert("01K00000000000000000000002", 1_000);
    raw_insert("01K00000000000000000000001", 1_000);
    let latest = store.latest_correction(&u.id).unwrap().unwrap();
    assert_eq!(latest.id.to_string(), "01K00000000000000000000002");

    raw_insert("01K00000000000000000000000", 2_000);
    raw_insert("01K00000000000000000000009", 1_500);
    let latest = store.latest_correction(&u.id).unwrap().unwrap();
    assert_eq!(latest.id.to_string(), "01K00000000000000000000000");
}

fn sync_times(store: &Store, table: &str, id: &str) -> (i64, i64, Option<i64>) {
    store
        .conn
        .query_row(
            &format!("SELECT created_at, updated_at, deleted_at FROM {table} WHERE id = ?1"),
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

#[test]
fn tombstone_advances_updated_at() {
    // 2단계 동기화는 updated_at 으로 최신 변경을 고른다. 톰스톤이 updated_at 을 올리지 않으면
    // 다른 기기의 옛 행이 삭제를 덮어 되살린다.
    let (store, device) = store_with_device();
    let u = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );
    let c = correct(&store, &device, &u, "c");
    // 같은 밀리초면 updated_at 을 안 올려도 created_at == deleted_at 이라 구분이 안 된다.
    std::thread::sleep(std::time::Duration::from_millis(5));
    assert!(store.delete_correction(&c.id).unwrap());
    assert!(store.delete_utterance(&u.id).unwrap());

    for (table, id) in [
        ("utterance", u.id.to_string()),
        ("correction", c.id.to_string()),
    ] {
        let (created_at, updated_at, deleted_at) = sync_times(&store, table, &id);
        assert_eq!(deleted_at, Some(updated_at), "{table}");
        assert!(
            updated_at > created_at,
            "{table}: {updated_at} <= {created_at}"
        );
    }
}

#[test]
fn busy_timeout_is_set_on_every_open() {
    let dir = tempfile::tempdir().unwrap();
    let file = Store::open(dir.path().join("talkloft.db")).unwrap();
    let memory = store();
    for store in [&file, &memory] {
        let ms: i64 = store
            .conn
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ms, 5_000);
    }
}

// --- 읽기 전용 열기 (D-17: 앱이 쓰는 중에 CLI 가 읽는다) ---

/// 폴더 안 파일마다 (이름, 크기, 수정 시각, 내용 해시). 읽기 전용 열기 전후를 비교한다.
fn dir_snapshot(dir: &std::path::Path) -> Vec<(String, u64, std::time::SystemTime, u64)> {
    use std::hash::{Hash, Hasher};
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            let meta = e.metadata().unwrap();
            (
                e.file_name().to_string_lossy().into_owned(),
                meta.len(),
                meta.modified().unwrap(),
                {
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    std::fs::read(e.path()).unwrap().hash(&mut h);
                    h.finish()
                },
            )
        })
        .collect();
    files.sort();
    files
}

/// 앱이 기록을 남기고 닫은 DB 파일.
fn closed_file_store(dir: &std::path::Path) -> (std::path::PathBuf, Utterance) {
    let path = dir.join("talkloft.db");
    let store = Store::open(&path).unwrap();
    let device = store.register_device("host").unwrap();
    let pv = prompt_version(&store, &device, "sha256:pv");
    let utterance = insert(&store, &device, full_fields(pv.id));
    correct(&store, &device, &utterance, "fixed");
    drop(store);
    (path, utterance)
}

// --- 판 올리기 전 백업 (distribution.md 「버전과 호환」) ---

/// 시험용 2판 기록 DB 마이그레이션. 1판은 실제 것, 2판은 열 하나를 더한다.
fn record_two_versions() -> rusqlite_migration::Migrations<'static> {
    rusqlite_migration::Migrations::new(vec![
        rusqlite_migration::M::up(include_str!("migrations/0001_init.sql")),
        rusqlite_migration::M::up("ALTER TABLE device ADD COLUMN note TEXT;"),
    ])
}

fn file_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn record_db_upgrade_backs_up_the_previous_version_first() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = closed_file_store(dir.path());

    let store = Store::open_with(&path, &record_two_versions(), 2).unwrap();
    assert_eq!(store.schema_version().unwrap(), 2);

    let backup = dir.path().join("talkloft.db.bak-1");
    assert!(backup.exists(), "{:?}", file_names(dir.path()));
    let old = rusqlite::Connection::open(&backup).unwrap();
    let version: u32 = old
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 1, "backup is the pre-upgrade schema");
    let names: i64 = old
        .query_row("SELECT count(*) FROM device WHERE name = 'host'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(names, 1);
    let old = Store { conn: old };
    assert!(
        table_info(&old, "device").iter().all(|c| c.name != "note"),
        "backup taken before the migration ran"
    );
}

#[test]
fn record_db_backup_includes_commits_still_in_the_wal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("talkloft.db");
    let store = Store::open(&path).unwrap();
    store.register_device("host").unwrap();
    // 닫을 때 WAL 을 본 파일로 옮겨 쓰지 않게 한다 — 앱이 비정상 종료한 뒤와 같다.
    store
        .conn
        .set_db_config(
            rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
            true,
        )
        .unwrap();
    drop(store);
    assert!(dir.path().join("talkloft.db-wal").exists());

    Store::open_with(&path, &record_two_versions(), 2).unwrap();
    let old = rusqlite::Connection::open(dir.path().join("talkloft.db.bak-1")).unwrap();
    let count: i64 = old
        .query_row("SELECT count(*) FROM device", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn record_db_backup_does_not_overwrite_an_earlier_one() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = closed_file_store(dir.path());
    let earlier = dir.path().join("talkloft.db.bak-1");
    std::fs::write(&earlier, b"earlier backup").unwrap();
    std::fs::write(dir.path().join("talkloft.db.bak-1-2"), b"second").unwrap();

    Store::open_with(&path, &record_two_versions(), 2).unwrap();
    assert_eq!(std::fs::read(&earlier).unwrap(), b"earlier backup");
    assert_eq!(
        std::fs::read(dir.path().join("talkloft.db.bak-1-2")).unwrap(),
        b"second"
    );
    assert!(dir.path().join("talkloft.db.bak-1-3").exists());
}

/// 마이그레이션이 실패하면 판을 올리지 않는다(한 트랜잭션이라 롤백). 백업은 그 전에 만들어 남는다.
#[test]
fn record_db_failed_upgrade_keeps_the_backup_and_rolls_back() {
    let dir = tempfile::tempdir().unwrap();
    let (path, utterance) = closed_file_store(dir.path());
    let broken = rusqlite_migration::Migrations::new(vec![
        rusqlite_migration::M::up(include_str!("migrations/0001_init.sql")),
        rusqlite_migration::M::up("ALTER TABLE no_such_table ADD COLUMN note TEXT;"),
    ]);

    assert!(matches!(
        Store::open_with(&path, &broken, 2),
        Err(Error::Migration(_))
    ));
    assert!(
        dir.path().join("talkloft.db.bak-1").exists(),
        "{:?}",
        file_names(dir.path())
    );
    let store = Store::open_read_only(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), 1);
    assert_eq!(store.get_utterance(&utterance.id).unwrap(), Some(utterance));
}

/// 기록 DB도 설정 DB와 같다(D-41): 원본이 그대로면 실패한 판 올리기를 몇 번 거듭해도 백업은 하나다.
#[test]
fn record_db_repeated_failed_upgrades_reuse_the_backup_until_the_db_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = closed_file_store(dir.path());
    let broken = rusqlite_migration::Migrations::new(vec![
        rusqlite_migration::M::up(include_str!("migrations/0001_init.sql")),
        rusqlite_migration::M::up("ALTER TABLE no_such_table ADD COLUMN note TEXT;"),
    ]);
    let backups = || {
        file_names(dir.path())
            .into_iter()
            .filter(|n| n.contains(".bak-"))
            .collect::<Vec<_>>()
    };

    for _ in 0..3 {
        assert!(Store::open_with(&path, &broken, 2).is_err());
    }
    assert_eq!(backups(), ["talkloft.db.bak-1"]);

    let store = Store::open(&path).unwrap();
    store.register_device("another").unwrap();
    drop(store);
    assert!(Store::open_with(&path, &broken, 2).is_err());
    assert_eq!(backups(), ["talkloft.db.bak-1", "talkloft.db.bak-1-2"]);
}

/// 행 수는 그대로이고 값만 바뀐 원본도 바뀐 것으로 본다(D-41). 톰스톤은 행을 지우지 않고 `deleted_at` 만 고친다.
#[test]
fn record_db_failed_upgrade_backs_up_again_when_only_a_value_changed() {
    let dir = tempfile::tempdir().unwrap();
    let (path, utterance) = closed_file_store(dir.path());
    let broken = rusqlite_migration::Migrations::new(vec![
        rusqlite_migration::M::up(include_str!("migrations/0001_init.sql")),
        rusqlite_migration::M::up("ALTER TABLE no_such_table ADD COLUMN note TEXT;"),
    ]);

    assert!(Store::open_with(&path, &broken, 2).is_err());
    assert!(dir.path().join("talkloft.db.bak-1").exists());

    let store = Store::open(&path).unwrap();
    assert!(store.delete_utterance(&utterance.id).unwrap());
    drop(store);
    assert!(Store::open_with(&path, &broken, 2).is_err());
    assert!(
        dir.path().join("talkloft.db.bak-1-2").exists(),
        "{:?}",
        file_names(dir.path())
    );
}

/// 백업에 실패하면 판을 올리지 않는다(distribution.md 「버전과 호환」). 백업 자리를 없는 폴더를 가리키는 심볼릭
/// 링크로 막는다 — `exists()` 는 링크를 따라가 빈 자리로 보고, `VACUUM INTO` 는 그 링크로 파일을 만들지 못한다.
#[cfg(unix)]
#[test]
fn record_db_backup_failure_leaves_the_version_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = closed_file_store(dir.path());
    std::os::unix::fs::symlink(
        dir.path().join("missing").join("x.db"),
        dir.path().join("talkloft.db.bak-1"),
    )
    .unwrap();

    assert!(Store::open_with(&path, &record_two_versions(), 2).is_err());
    let store = Store::open_read_only(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), 1);
    assert!(
        table_info(&store.0, "device")
            .iter()
            .all(|c| c.name != "note"),
        "migration did not run"
    );
}

#[test]
fn record_db_is_not_backed_up_when_created_or_already_current() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("talkloft.db");
    drop(Store::open(&path).unwrap());
    drop(Store::open(&path).unwrap());
    assert!(
        file_names(dir.path()).iter().all(|n| !n.contains(".bak-")),
        "{:?}",
        file_names(dir.path())
    );
}

#[test]
fn read_only_open_reads_rows() {
    let dir = tempfile::tempdir().unwrap();
    let (path, utterance) = closed_file_store(dir.path());
    let store = Store::open_read_only(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    assert_eq!(
        store.get_utterance(&utterance.id).unwrap(),
        Some(utterance.clone())
    );
    assert_eq!(
        store.recent_utterances(10).unwrap(),
        vec![utterance.clone()]
    );
    assert!(store.latest_correction(&utterance.id).unwrap().is_some());
}

#[test]
fn read_only_open_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (path, utterance) = closed_file_store(dir.path());
    let before = dir_snapshot(dir.path());
    // 수정 시각이 바뀌었는지 보이도록 시계가 넘어가게 둔다.
    std::thread::sleep(std::time::Duration::from_millis(20));
    {
        let store = Store::open_read_only(&path).unwrap();
        store.recent_utterances(10).unwrap();
        store.get_utterance(&utterance.id).unwrap();
        store.latest_correction(&utterance.id).unwrap();
    }
    let after = dir_snapshot(dir.path());
    // DB 파일은 내용·크기·수정 시각이 그대로다.
    let db = |files: &[(String, u64, std::time::SystemTime, u64)]| {
        files.iter().find(|f| f.0 == "talkloft.db").cloned()
    };
    assert_eq!(db(&after), db(&before));
    // WAL DB 는 읽기만 해도 SQLite 가 `-shm`(공유 메모리 색인)과 빈 `-wal` 을 만든다(sqlite.org/wal.html
    // 「Read-Only Databases」). 앱이 동시에 써도 안전하게 읽으려면 필요한 조정 파일이다. 기록이 들어가는
    // `-wal` 이 비어 있으면 아무것도 쓰지 않은 것이다.
    for (name, len, _, _) in &after {
        match name.as_str() {
            "talkloft.db" | "talkloft.db-shm" => {}
            "talkloft.db-wal" => assert_eq!(*len, 0, "wrote WAL frames"),
            other => panic!("unexpected file {other}"),
        }
    }
}

#[test]
fn read_only_store_rejects_writes() {
    let dir = tempfile::tempdir().unwrap();
    let (path, utterance) = closed_file_store(dir.path());
    let store = Store::open_read_only(&path).unwrap();
    // 바깥에서는 쓰기 메서드를 부를 수 없다(`ReadOnlyStore` 의 compile_fail 문서 시험). 안쪽 연결도 읽기 전용으로
    // 열렸는지 본다.
    assert!(store.0.register_device("other").is_err());
    assert!(store.0.delete_utterance(&utterance.id).is_err());
    drop(store);
    let store = Store::open(&path).unwrap();
    assert!(store.get_utterance(&utterance.id).unwrap().is_some());
}

#[test]
fn read_only_open_does_not_create_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("talkloft.db");
    assert!(Store::open_read_only(&path).is_err());
    assert!(!path.exists());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn read_only_open_rejects_newer_schema() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = closed_file_store(dir.path());
    let newer = SCHEMA_VERSION + 1;
    Store::open(&path)
        .unwrap()
        .conn
        .pragma_update(None, "user_version", newer)
        .unwrap();
    match Store::open_read_only(&path) {
        Err(Error::SchemaTooNew { found, supported }) => {
            assert_eq!((found, supported), (newer, SCHEMA_VERSION));
        }
        Err(other) => panic!("unexpected error: {other}"),
        Ok(_) => panic!("opened a newer schema"),
    }
}

#[test]
fn read_only_open_rejects_unmigrated_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("talkloft.db");
    // 빈 파일은 SQLite 에게 빈 DB(user_version 0)다. 마이그레이션은 읽기 전용 열기가 하지 않는다.
    std::fs::write(&path, b"").unwrap();
    match Store::open_read_only(&path) {
        Err(Error::SchemaTooOld { found, supported }) => {
            assert_eq!((found, supported), (0, SCHEMA_VERSION));
        }
        Err(other) => panic!("unexpected error: {other}"),
        Ok(_) => panic!("opened an unmigrated file"),
    }
    assert_eq!(std::fs::read(&path).unwrap(), b"");
}

#[test]
fn read_only_open_sees_rows_while_writer_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("talkloft.db");
    let writer = Store::open(&path).unwrap();
    let device = writer.register_device("host").unwrap();
    let first = insert(
        &writer,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );
    let reader = Store::open_read_only(&path).unwrap();
    assert_eq!(reader.recent_utterances(10).unwrap(), vec![first.clone()]);
    let second = insert(
        &writer,
        &device,
        UtteranceFields::new(UtteranceStatus::Failed),
    );
    assert_eq!(reader.recent_utterances(10).unwrap(), vec![second, first]);
}

#[test]
fn read_only_open_sets_busy_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = closed_file_store(dir.path());
    let store = Store::open_read_only(&path).unwrap();
    let ms: i64 = store
        .0
        .conn
        .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ms, 5_000);
}

#[test]
fn restore_device_recreates_a_lost_row_with_the_same_id() {
    let dir = tempfile::tempdir().unwrap();
    let id = Store::open(dir.path().join("old.db"))
        .unwrap()
        .register_device("host")
        .unwrap()
        .id;
    // DB 를 지우고 새로 만든 경우: 이 기기 ID 는 runtime 의 `device_id` 파일에만 남아 있다.
    let store = Store::open(dir.path().join("new.db")).unwrap();
    assert!(store.get_device(&id).unwrap().is_none());

    let device = store.restore_device(id, "host-2").unwrap();

    assert_eq!(device.id, id);
    assert_eq!(device.device_id, id);
    assert_eq!(device.name, "host-2");
    assert_eq!(device.deleted_at, None);
    assert_eq!(store.get_device(&id).unwrap(), Some(device));
}

#[test]
fn restore_device_revives_a_tombstoned_row_and_keeps_its_creation_time() {
    let (store, device) = store_with_device();
    store
        .conn
        .execute(
            "UPDATE device SET deleted_at = ?1 WHERE id = ?2",
            params![device.created_at.0 + 1, device.id],
        )
        .unwrap();
    assert!(store.get_device(&device.id).unwrap().is_none());

    let restored = store.restore_device(device.id, "test-host").unwrap();

    assert_eq!(restored.deleted_at, None);
    assert_eq!(restored.created_at, device.created_at);
    assert!(restored.updated_at >= device.updated_at);
}

#[test]
fn restore_device_returns_a_live_row_unchanged() {
    let (store, device) = store_with_device();

    let restored = store.restore_device(device.id, "other-name").unwrap();

    assert_eq!(restored, device);
}

// --- 플레이그라운드의 제안·적용 (playground.md 「저장소 변경」, B) ---

#[test]
fn playground_open_needs_an_existing_db_of_this_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("talkloft.db");
    assert!(Store::open_for_playground(&path).is_err());
    assert!(!path.exists(), "created the file");

    let (path, _) = closed_file_store(dir.path());
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
    }
    assert!(matches!(
        Store::open_for_playground(&path),
        Err(Error::SchemaTooNew { .. })
    ));
}

#[test]
fn playground_store_writes_proposals_and_versions_only() {
    let dir = tempfile::tempdir().unwrap();
    let (path, utterance) = closed_file_store(dir.path());
    let device = utterance.device_id;
    let store = Store::open_for_playground(&path).unwrap();
    assert_eq!(
        store.read().get_utterance(&utterance.id).unwrap(),
        Some(utterance.clone())
    );

    let open = store
        .insert_prompt_proposal(&NewPromptProposal {
            device_id: device,
            patch_json: text("patch"),
            preview_json: Some(text("preview")),
            status: ProposalStatus::Open,
        })
        .unwrap();
    assert!(
        store
            .read()
            .applied_prompt_proposals(10)
            .unwrap()
            .is_empty()
    );

    assert!(
        store
            .mark_prompt_proposal_applied(&open.id, &text("applied"))
            .unwrap()
    );
    // 열린 제안만 바꾼다 — 두 번 적용으로 표시하지 않는다.
    assert!(
        !store
            .mark_prompt_proposal_applied(&open.id, &text("again"))
            .unwrap()
    );
    let applied = store.read().get_prompt_proposal(&open.id).unwrap().unwrap();
    assert_eq!(applied.status, ProposalStatus::Applied);
    assert_eq!(applied.preview_json, Some(text("applied")));
    assert!(applied.updated_at >= open.updated_at);
    assert_eq!(
        store.read().applied_prompt_proposals(10).unwrap(),
        vec![applied]
    );

    let first = store
        .save_prompt_version(&NewPromptVersion {
            id: PromptVersionId::new("sha256:aa"),
            device_id: device,
            base_version: "cleanup-v1".into(),
            system_text: text("system a"),
            layers_json: text("layers"),
            source: PromptVersionSource::AgentApply,
        })
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    let second = store
        .save_prompt_version(&NewPromptVersion {
            id: PromptVersionId::new("sha256:bb"),
            device_id: device,
            base_version: "cleanup-v1".into(),
            system_text: text("system b"),
            layers_json: text("layers"),
            source: PromptVersionSource::Rollback,
        })
        .unwrap();
    let versions = store.read().recent_prompt_versions(10).unwrap();
    // 이미 있던 버전(closed_file_store 가 남긴 것)까지 새것부터.
    assert_eq!(versions[0], second);
    assert_eq!(versions[1], first);
    assert_eq!(
        store.read().recent_prompt_versions(1).unwrap(),
        vec![second]
    );
}

/// D-20: API 제공자에 처음 보낼 때 알리려고 「이 프로필로 맥락을 LLM 에 보낸 발화가 있었나」를 본다. 프로필 없음은
/// `NULL` 끼리 맞고, LLM 을 건너뛴(짧은 발화) 맥락 발화·지운 발화는 세지 않는다.
#[test]
fn context_utterances_are_found_per_profile() {
    let (store, device) = store_with_device();
    let insert = |profile: Option<&str>, mode: UtteranceMode, llm: Option<&str>| {
        let mut f = UtteranceFields::new(UtteranceStatus::Inserted);
        f.profile_id = profile.map(str::to_owned);
        f.mode = Some(mode);
        f.llm_provider = llm.map(str::to_owned);
        store
            .insert_utterance(&NewUtterance {
                id: UtteranceId::new(),
                device_id: device.id,
                fields: f,
            })
            .unwrap()
    };
    assert!(!store.has_context_utterance(Some("messenger")).unwrap());
    insert(Some("messenger"), UtteranceMode::Dictate, Some("anthropic"));
    insert(Some("messenger"), UtteranceMode::DictateWithContext, None);
    assert!(!store.has_context_utterance(Some("messenger")).unwrap());
    let sent = insert(
        Some("messenger"),
        UtteranceMode::DictateWithContext,
        Some("anthropic"),
    );
    assert!(store.has_context_utterance(Some("messenger")).unwrap());
    assert!(!store.has_context_utterance(Some("docs")).unwrap());
    assert!(!store.has_context_utterance(None).unwrap());
    insert(None, UtteranceMode::DictateWithContext, Some("anthropic"));
    assert!(store.has_context_utterance(None).unwrap());
    store.delete_utterance(&sent.id).unwrap();
    assert!(!store.has_context_utterance(Some("messenger")).unwrap());
    // 명령 방식(D-20)도 선택 텍스트를 LLM 에 보낸 것이다.
    insert(Some("messenger"), UtteranceMode::Command, None);
    assert!(!store.has_context_utterance(Some("messenger")).unwrap());
    insert(Some("messenger"), UtteranceMode::Command, Some("anthropic"));
    assert!(store.has_context_utterance(Some("messenger")).unwrap());
}

#[test]
fn gone_utterances_reports_tombstoned_and_missing() {
    let (store, device) = store_with_device();
    let live = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );
    let deleted = insert(
        &store,
        &device,
        UtteranceFields::new(UtteranceStatus::Inserted),
    );
    store.delete_utterance(&deleted.id).unwrap();
    let missing = UtteranceId::new();

    let gone = store
        .gone_utterances(&[live.id, deleted.id, missing])
        .unwrap();

    assert_eq!(gone.deleted, [deleted.id].into_iter().collect());
    assert_eq!(gone.missing, [missing].into_iter().collect());
}
