//! 기록 몫(D-71 작업 D) 시험: 기본 꺼짐, 정한 열만, 두 기기 수렴, 더 새 값 판·모르는 값의 보류(D-78), 기록 DB 없음,
//! 가리키는 행 없음, 첫 동기화 바꾸기, 되감긴 서버.

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use talkloft_store::{
    CorrectionSource, DeviceId, HISTORY_SYNC_SCHEMA_VERSION, HistoryTable, NewCorrection,
    NewUtterance, OutputMode, SensitiveText, SettingsStore, SettingsTable, StatsQuery, Store,
    UnixMillis, UtteranceFields, UtteranceId, UtteranceMode, UtteranceStatus,
};

use super::*;
use crate::envelope::{open_plain, row_id, seal_raw};

struct Counter(u64);

impl RandomSource for Counter {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), RandomUnavailable> {
        for b in out {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *b = (self.0 >> 56) as u8;
        }
        Ok(())
    }
}

struct Fixed(i64);

impl Clock for Fixed {
    fn now(&self) -> UnixMillis {
        UnixMillis(self.0)
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(out) => out,
        Poll::Pending => panic!("memory transport completes immediately"),
    }
}

fn key() -> SyncKey {
    SyncKey::generate(&mut Counter(1)).unwrap()
}

const SECRET_SELECTION: &str = "selected-from-another-app";
const SECRET_TRACE: &str = "llm-raw-output-trace";

struct Rig {
    _dir: tempfile::TempDir,
    store: SettingsStore,
    history: Store,
    client: SyncClient<Counter, Fixed>,
    transport: MemoryTransport,
    device: DeviceId,
}

fn rig(server: &MemoryServer, n: u128) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SettingsStore::open(SettingsStore::path_in(dir.path())).unwrap();
    let device = DeviceId::from_ulid(n.into());
    connect(&mut store, "memory://", "acct", device, UnixMillis(1)).unwrap();
    let history = Store::open(dir.path().join("talkloft.db")).unwrap();
    history
        .restore_device(device, &format!("host-{n}"))
        .unwrap();
    Rig {
        _dir: dir,
        store,
        history,
        client: SyncClient::new(key().derive(), device, Counter(n as u64 + 100), Fixed(1)),
        transport: server.transport(),
        device,
    }
}

impl Rig {
    fn set_history(&mut self, on: bool) {
        set_scope_enabled(
            &mut self.store,
            self.device,
            Scope::History,
            on,
            UnixMillis(1),
        )
        .unwrap();
    }

    fn sync(&mut self) -> SyncReport {
        block_on(self.client.sync_now_with_history(
            &mut self.store,
            &mut self.history,
            &mut self.transport,
            &mut AcceptAll,
        ))
        .unwrap()
    }

    /// 트레이스·선택 텍스트까지 채운 발화 하나.
    fn say(&self, text: &str) -> UtteranceId {
        let id = UtteranceId::new();
        let mut f = UtteranceFields::new(UtteranceStatus::InsertUnconfirmed);
        f.app_id = Some("com.example.editor".into());
        f.profile_id = Some("work".into());
        f.raw_text = Some(SensitiveText::new(format!("raw {text}")));
        f.replaced_text = Some(SensitiveText::new(format!("replaced {text}")));
        f.final_text = Some(SensitiveText::new(format!("final {text}")));
        f.mode = Some(UtteranceMode::DictateWithContext);
        f.output_mode = Some(OutputMode::Preview);
        f.selected_text = Some(SensitiveText::new(SECRET_SELECTION));
        f.selected_text_len = Some(25);
        f.llm_raw_output = Some(SensitiveText::new(SECRET_TRACE));
        f.chunks_json = Some(SensitiveText::new("[]"));
        f.audio_ms = Some(1200);
        self.history
            .insert_utterance(&NewUtterance {
                id,
                device_id: self.device,
                fields: f,
            })
            .unwrap();
        id
    }

    fn correct(&self, utterance: UtteranceId, text: &str) {
        self.history
            .add_correction(&NewCorrection {
                utterance_id: utterance,
                device_id: self.device,
                corrected_text: SensitiveText::new(text),
                source: CorrectionSource::HistoryEdit,
                edit_ops_json: None,
                use_as_example: true,
            })
            .unwrap();
    }

    fn held(&self) -> Option<HoldReason> {
        self.store
            .sync_scopes()
            .unwrap()
            .into_iter()
            .find(|s| s.scope == "history")
            .and_then(|s| s.held_reason)
            .map(|r| serde_json::from_str(&r).unwrap())
    }
}

fn history_envelopes(server: &MemoryServer) -> Vec<talkloft_sync_proto::Envelope> {
    server
        .rows()
        .into_values()
        .map(|(_, e)| e)
        .filter(|e| HistoryTable::from_name(&e.collection).is_some())
        .collect()
}

#[test]
fn history_is_off_until_turned_on_and_nothing_of_it_leaves_before() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    a.say("one");
    a.sync();
    assert!(history_envelopes(&server).is_empty());
    assert_eq!(pending_history(&a.store, &a.history).unwrap(), vec![]);

    a.set_history(true);
    assert_eq!(pending_history(&a.store, &a.history).unwrap().len(), 2);
    a.sync();
    let collections: Vec<String> = history_envelopes(&server)
        .into_iter()
        .map(|e| e.collection)
        .collect();
    assert_eq!(collections.len(), 2);
    assert!(collections.contains(&"device".to_owned()));
    assert!(collections.contains(&"utterance".to_owned()));
    assert_eq!(pending_count(&a.store, Some(&a.history)).unwrap(), 0);
}

#[test]
fn only_the_result_columns_go_in_the_envelope() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    a.set_history(true);
    let id = a.say("one");
    a.correct(id, "fixed one");
    a.sync();
    let keys = key().derive();
    let mut seen = Vec::new();
    for envelope in history_envelopes(&server) {
        let plain = open_plain(&keys, "acct", &envelope);
        assert_eq!(plain["schema"], HISTORY_SYNC_SCHEMA_VERSION);
        assert_eq!(plain["position"], serde_json::Value::Null);
        let body: serde_json::Value =
            serde_json::from_str(plain["body"].as_str().unwrap()).unwrap();
        let mut keys: Vec<&str> = body
            .as_object()
            .unwrap()
            .keys()
            .map(|k| k.as_str())
            .collect();
        keys.sort_unstable();
        seen.push((envelope.collection.clone(), keys.join(",")));
        let text = plain.to_string();
        assert!(
            !text.contains(SECRET_SELECTION),
            "selected text never syncs"
        );
        assert!(!text.contains(SECRET_TRACE), "trace columns never sync");
    }
    seen.sort();
    assert_eq!(
        seen,
        vec![
            (
                "correction".to_owned(),
                "corrected_text,created_at,edit_ops_json,source,use_as_example,utterance_id"
                    .to_owned()
            ),
            ("device".to_owned(), "created_at,name".to_owned()),
            (
                "utterance".to_owned(),
                "app_id,created_at,final_text,mode,output_mode,profile_id,raw_text,replaced_text,status"
                    .to_owned()
            ),
        ]
    );
}

#[test]
fn two_devices_end_with_the_same_history_and_corrections() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    a.set_history(true);
    b.set_history(true);
    let from_a = a.say("from a");
    a.sync();
    let report = b.sync();
    assert_eq!(report.pulls[0].applied.get(&Scope::History), Some(&2));

    let got = b.history.get_utterance(&from_a).unwrap().unwrap();
    assert_eq!(got.device_id, a.device);
    assert_eq!(
        got.fields.final_text,
        Some(SensitiveText::new("final from a"))
    );
    assert_eq!(got.fields.raw_text, Some(SensitiveText::new("raw from a")));
    assert_eq!(got.fields.mode, Some(UtteranceMode::DictateWithContext));
    assert_eq!(got.fields.output_mode, Some(OutputMode::Preview));
    assert_eq!(got.fields.selected_text, None);
    assert_eq!(got.fields.llm_raw_output, None);
    assert_eq!(got.fields.audio_ms, None);
    assert_eq!(
        b.history.get_device(&a.device).unwrap().unwrap().name,
        "host-1"
    );

    // B 가 A 의 발화를 고치면(수정은 B 의 새 행) A 에 온다.
    b.correct(from_a, "fixed on b");
    b.sync();
    a.sync();
    let latest = a.history.latest_correction(&from_a).unwrap().unwrap();
    assert_eq!(latest.corrected_text, SensitiveText::new("fixed on b"));
    assert_eq!(latest.device_id, b.device);

    // 만든 기기의 상태 바꾸기도 퍼진다(시각이 오르므로 나중 판).
    assert!(
        a.history
            .update_utterance_status(
                &from_a,
                UtteranceStatus::InsertUnconfirmed,
                UtteranceStatus::Inserted
            )
            .unwrap()
    );
    a.sync();
    b.sync();
    assert_eq!(
        b.history
            .get_utterance(&from_a)
            .unwrap()
            .unwrap()
            .fields
            .status,
        UtteranceStatus::Inserted
    );
    // 더 바뀐 것이 없으면 다시 받아도 얹지 않고 올릴 것도 없다.
    let again = b.sync();
    assert!(again.pulls.iter().all(|p| p.applied.is_empty()));
    assert_eq!(pending_count(&b.store, Some(&b.history)).unwrap(), 0);
    assert_eq!(pending_count(&a.store, Some(&a.history)).unwrap(), 0);
}

/// D-78: 이 기기가 모르는 값(더 새 판 앱이 더한 `status`)이 든 기록 봉투를 받아도 기록 목록·통계는 그대로 읽히고,
/// 설정 몫은 그대로 받는다. 기록 몫만 보류하고 앱을 올리라고 알린다.
#[test]
fn a_newer_history_value_version_holds_only_the_history_scope() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    a.set_history(true);
    b.set_history(true);
    a.say("known");
    a.store
        .write_at(a.device, UnixMillis(10), |w| {
            w.put_vocabulary_term("React", "V")
        })
        .unwrap();
    a.sync();

    let keys = key().derive();
    let id = UtteranceId::new().to_string();
    let rid = row_id(&keys, "utterance", &id);
    let plain = serde_json::json!({
        "collection": "utterance", "key": id, "updated_at": 5,
        "updated_by": a.device.to_string(), "deleted_at": null, "position": null,
        "body": r#"{"created_at":5,"status":"some_new_status"}"#,
        "schema": HISTORY_SYNC_SCHEMA_VERSION + 1
    });
    server.replace(
        &rid,
        seal_raw(&keys, "acct", "utterance", &rid, &plain, [7; 24]),
    );

    let report = b.sync();
    let expected = HoldReason::NewerSchema {
        found: HISTORY_SYNC_SCHEMA_VERSION + 1,
        // 견준 판은 기록 값 판이다(설정 DB 스키마 판이 아니다).
        supported: HISTORY_SYNC_SCHEMA_VERSION,
    };
    assert_eq!(report.pulls[0].held.get(&Scope::History), Some(&expected));
    assert_eq!(
        report.pulls[0].held.len(),
        1,
        "only the history scope is held"
    );
    assert_eq!(b.held(), Some(expected));
    assert!(
        b.store
            .rows(SettingsTable::VocabularyTerm)
            .unwrap()
            .iter()
            .any(|r| r.key == "React"),
        "settings scopes still apply"
    );
    // 기록 몫은 하나도 얹지 않았고, 목록·통계 읽기는 깨지지 않는다.
    assert!(
        b.history
            .get_utterance(&UtteranceId::new())
            .unwrap()
            .is_none()
    );
    assert_eq!(b.history.recent_utterances(50).unwrap().len(), 0);
    b.history.stats_rows(&StatsQuery::default()).unwrap();
    // 보류된 기록 몫의 이 기기 변경은 올리지 않는다.
    b.say("b's own");
    assert_eq!(pending_history(&b.store, &b.history).unwrap(), vec![]);
}

#[test]
fn an_unknown_value_in_a_same_version_envelope_is_held_as_unreadable() {
    let server = MemoryServer::new();
    let mut b = rig(&server, 2);
    b.set_history(true);
    let keys = key().derive();
    let other = DeviceId::from_ulid(1u128.into()).to_string();
    let id = UtteranceId::new().to_string();
    let rid = row_id(&keys, "utterance", &id);
    let body = serde_json::json!({
        "created_at": 5, "app_id": null, "profile_id": null, "raw_text": null,
        "replaced_text": null, "final_text": "x", "status": "teleported", "mode": null,
        "output_mode": null
    })
    .to_string();
    let plain = serde_json::json!({
        "collection": "utterance", "key": id, "updated_at": 5, "updated_by": other,
        "deleted_at": null, "position": null, "body": body, "schema": HISTORY_SYNC_SCHEMA_VERSION
    });
    server.replace(
        &rid,
        seal_raw(&keys, "acct", "utterance", &rid, &plain, [8; 24]),
    );
    let report = b.sync();
    assert_eq!(
        report.pulls[0].held.get(&Scope::History),
        Some(&HoldReason::Unreadable)
    );
    assert_eq!(b.history.recent_utterances(50).unwrap().len(), 0);
    b.history.stats_rows(&StatsQuery::default()).unwrap();
}

#[test]
fn a_history_scope_without_a_history_database_refuses_to_sync() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    a.set_history(true);
    let result = block_on(
        a.client
            .sync_now(&mut a.store, &mut a.transport, &mut AcceptAll),
    );
    assert!(matches!(result, Err(SyncError::HistoryUnavailable)));
    // 꺼져 있으면 기록 DB 없이도 돈다(설정만).
    a.set_history(false);
    block_on(
        a.client
            .sync_now(&mut a.store, &mut a.transport, &mut AcceptAll),
    )
    .unwrap();
}

#[test]
fn a_correction_whose_utterance_never_arrived_holds_history_instead_of_failing() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    a.set_history(true);
    b.set_history(true);
    let lost = a.say("lost");
    a.correct(lost, "fix");
    a.sync();
    // 서버가 발화 행을 잃었다(정직하지 않은 복원 등).
    let keys = key().derive();
    let lost_rid = row_id(&keys, "utterance", &lost.to_string());
    let mut rows = server.rows();
    rows.remove(&lost_rid);
    let snapshot_rows: Vec<_> = rows.into_iter().collect();
    let fresh = MemoryServer::new();
    for (rid, (_, envelope)) in snapshot_rows {
        fresh.replace(&rid, envelope);
    }
    b.transport = fresh.transport();
    let report = b.sync();
    assert!(matches!(
        report.pulls[0].held.get(&Scope::History),
        Some(HoldReason::Rejected { .. })
    ));
    // 기기 행은 앞 쪽이라 들어왔을 수 있지만 수정은 얹지 않았다.
    assert!(b.history.latest_correction(&lost).unwrap().is_none());
    assert!(b.pull_seq_below(fresh.last_seq() + 1));
}

impl Rig {
    fn pull_seq_below(&self, bound: u64) -> bool {
        self.store.sync_connection().unwrap().unwrap().pull_seq < bound
    }
}

#[test]
fn replacing_with_server_values_on_first_sync_keeps_this_devices_history() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    a.set_history(true);
    a.say("server side");
    a.sync();

    let mut b = rig(&server, 2);
    b.set_history(true);
    let mine = b.say("only here");
    block_on(b.client.sync_first_with_history(
        &mut b.store,
        &mut b.history,
        &mut b.transport,
        &mut AcceptAll,
        FirstSync::Replace,
    ))
    .unwrap();
    assert!(b.history.get_utterance(&mine).unwrap().is_some());
    assert_eq!(b.history.recent_utterances(50).unwrap().len(), 2);
    a.sync();
    assert!(a.history.get_utterance(&mine).unwrap().is_some());
}

#[test]
fn a_rewound_server_gets_this_devices_history_again() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    a.set_history(true);
    let backup = server.snapshot();
    let id = a.say("before the restore");
    a.sync();
    a.sync();
    assert!(!history_envelopes(&server).is_empty());
    server.restore(&backup);
    assert!(history_envelopes(&server).is_empty());
    let report = a.sync();
    assert!(report.rewound());
    let keys = key().derive();
    assert!(
        server
            .rows()
            .contains_key(&row_id(&keys, "utterance", &id.to_string()))
    );
}

#[test]
fn turning_history_off_stops_it_and_turning_it_on_fetches_it_again() {
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    a.set_history(true);
    a.say("first");
    a.sync();
    b.sync();
    assert_eq!(b.history.recent_utterances(50).unwrap().len(), 0);
    b.set_history(true);
    b.sync();
    assert_eq!(b.history.recent_utterances(50).unwrap().len(), 1);

    a.set_history(false);
    a.say("second");
    a.sync();
    let utterances = history_envelopes(&server)
        .into_iter()
        .filter(|e| e.collection == "utterance")
        .count();
    assert_eq!(
        utterances, 1,
        "the second one stays on a while history is off"
    );
}

/// D-71 「확인할 것」: 하루 100건 1년치(약 3만 6천 행)를 처음 올리고 다른 기기가 받는 데 걸리는 시간. 메모리 서버라
/// 네트워크 시간은 빠진다(봉투 만들기·열기·기록 DB 쓰기만). `cargo test -p talkloft-sync --release -- --ignored
/// first_upload_of_a_year --nocapture` 로 잰다.
#[test]
#[ignore = "measurement, run by hand"]
fn first_upload_of_a_year_of_history() {
    let n: usize = std::env::var("TALKLOFT_SYNC_HISTORY_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(36_500);
    let server = MemoryServer::new();
    let mut a = rig(&server, 1);
    let mut b = rig(&server, 2);
    for i in 0..n {
        let id = a.say(&format!(
            "utterance number {i} with a sentence of ordinary length"
        ));
        if i % 10 == 0 {
            a.correct(id, "a corrected sentence of ordinary length");
        }
    }
    a.set_history(true);
    let started = std::time::Instant::now();
    a.sync();
    let pushed = started.elapsed();
    let bytes: usize = history_envelopes(&server)
        .iter()
        .map(|e| e.ciphertext.len() + e.nonce.len() + e.row_id.len())
        .sum();
    b.set_history(true);
    let started = std::time::Instant::now();
    b.sync();
    let pulled = started.elapsed();
    assert_eq!(b.history.recent_utterances(u32::MAX).unwrap().len(), n);
    eprintln!(
        "rows={} push={pushed:?} pull+apply={pulled:?} envelope_chars={bytes}",
        history_envelopes(&server).len()
    );
}
