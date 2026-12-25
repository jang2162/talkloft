//! `talkloft stats` 를 실행 파일로 끝까지 돌리는 시험. 임시 데이터 폴더에 설정 DB 와 기록 DB 를 만들어 읽는다.
//! 시간대는 `TZ` 로 정한다(서울, +9).

mod common;

use std::path::{Path, PathBuf};
use std::process::Output;

use common::Sandbox;
use serde_json::{Value, json};
use talkloft_store::{
    CorrectionSource, NewCorrection, NewUtterance, SCHEMA_VERSION, SensitiveText, Store,
    UtteranceFields, UtteranceId, UtteranceStatus,
};

const HOUR: i64 = 3_600_000;
/// 2026-11-01 00:00 서울(= 2026-10-31 15:00 UTC).
const NOV1_SEOUL: i64 = 1_793_458_800_000;

struct Fixture {
    _dir: tempfile::TempDir,
    data_dir: PathBuf,
}

impl Fixture {
    fn db(&self) -> PathBuf {
        self.data_dir.join("talkloft.db")
    }
}

fn put(store: &Store, device: talkloft_store::DeviceId, fields: UtteranceFields) -> UtteranceId {
    let id = UtteranceId::new();
    store
        .insert_utterance(&NewUtterance {
            id,
            device_id: device,
            fields,
        })
        .unwrap();
    id
}

fn inserted(text: &str, profile: &str) -> UtteranceFields {
    let mut f = UtteranceFields::new(UtteranceStatus::Inserted);
    f.final_text = Some(SensitiveText::new(text));
    f.profile_id = Some(profile.into());
    f.app_id = Some("com.tinyspeck.slackmacgap".into());
    f.audio_ms = Some(1_000);
    f.latency_ms = Some(800);
    f
}

/// 시각은 저장소가 지금으로 쓰므로, 다 쓴 뒤 SQL 로 옮긴다.
fn set_times(db: &Path, times: &[(UtteranceId, i64)]) {
    let conn = rusqlite::Connection::open(db).unwrap();
    for (id, at) in times {
        conn.execute(
            "UPDATE utterance SET created_at = ?1 WHERE id = ?2",
            rusqlite::params![at, id.to_string()],
        )
        .unwrap();
    }
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    common::settings_db(
        &data_dir,
        &[
            ("stats.typing_cpm", json!(600)),
            (
                "stats.prices",
                json!({ "anthropic-fast": { "input_per_mtok": 1.0, "output_per_mtok": 5.0, "currency": "USD" } }),
            ),
        ],
    );
    let db = data_dir.join("talkloft.db");
    let store = Store::open(&db).unwrap();
    let device = store.register_device("host").unwrap().id;

    // 11-01 서울 23:30 (UTC 14:30): 채팅 프로필, Anthropic 으로 정리, 사용자가 고침.
    let mut a = inserted("안녕하세요 반가워요", "chat");
    a.llm_provider = Some("anthropic-fast".into());
    a.llm_model = Some("claude-haiku".into());
    a.llm_input_tokens = Some(1_000_000);
    a.llm_output_tokens = Some(200_000);
    let a = put(&store, device, a);
    store
        .add_correction(&NewCorrection {
            utterance_id: a,
            device_id: device,
            corrected_text: SensitiveText::new("안녕하세요, 반가워요"),
            source: CorrectionSource::HistoryEdit,
            edit_ops_json: None,
            use_as_example: false,
        })
        .unwrap();
    // 11-02 서울 00:30 (UTC 15:30 전날): 로컬 LLM, 단가 없음.
    let mut b = inserted("PR 올렸어", "code");
    b.llm_provider = Some("local".into());
    b.llm_model = Some("gemma".into());
    b.llm_input_tokens = Some(300);
    b.llm_output_tokens = Some(20);
    let b = put(&store, device, b);
    // 취소한 발화와 지운 발화는 사용량에 없다.
    let mut c = UtteranceFields::new(UtteranceStatus::Cancelled);
    c.audio_ms = Some(9_000);
    let c = put(&store, device, c);
    let d = put(&store, device, inserted("지운 것", "chat"));
    assert!(store.delete_utterance(&d).unwrap());
    // 기간 밖(10-30).
    let e = put(&store, device, inserted("기간 밖", "chat"));
    drop(store);
    set_times(
        &db,
        &[
            (a, NOV1_SEOUL + 23 * HOUR + 30 * 60_000),
            (b, NOV1_SEOUL + 24 * HOUR + 30 * 60_000),
            (c, NOV1_SEOUL + 2 * HOUR),
            (d, NOV1_SEOUL + 3 * HOUR),
            (e, NOV1_SEOUL - 2 * 24 * HOUR),
        ],
    );
    Fixture {
        _dir: dir,
        data_dir,
    }
}

fn talkloft(data_dir: &Path, args: &[&str]) -> Output {
    let sandbox = Sandbox::new();
    sandbox
        .command()
        .env("TZ", "Asia/Seoul")
        .arg("stats")
        .args(args)
        .arg("--data-dir")
        .arg(data_dir)
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

fn json_out(o: &Output) -> Value {
    assert!(o.status.success(), "stderr: {}", stderr(o));
    serde_json::from_str(&stdout(o)).unwrap_or_else(|e| panic!("{e}: {}", stdout(o)))
}

#[test]
fn json_report_for_local_dates() {
    let f = fixture();
    let out = talkloft(
        &f.data_dir,
        &["--since", "2026-11-01", "--until", "2026-11-02", "--json"],
    );
    let v = json_out(&out);
    assert_eq!(v["period"]["since_ms"], NOV1_SEOUL);
    assert_eq!(v["period"]["until_ms"], NOV1_SEOUL + 48 * HOUR);
    assert_eq!(v["period"]["timezone"], "Asia/Seoul");
    // 사용량: 입력한 두 발화만(취소·톰스톤·기간 밖 제외).
    assert_eq!(v["summary"]["dictations"], 2);
    assert_eq!(v["summary"]["chars"], 10 + 6);
    assert_eq!(v["summary"]["spoken_ms"], 2_000);
    // 16자 ÷ 600cpm = 1600ms − (말한 2000 + 대기 1600).
    assert_eq!(v["saved"]["typing_cpm"], 600);
    assert_eq!(v["saved"]["saved_ms"], 1_600 - 2_000 - 1_600);
    // 로컬 날짜로 나뉜다.
    let days: Vec<(String, i64)> = v["daily"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["date"].as_str().unwrap().to_owned(),
                d["chars"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        days,
        vec![("2026-11-01".into(), 10), ("2026-11-02".into(), 6)]
    );
    // 단가가 있는 제공자만 비용, 나머지는 토큰만.
    let providers = v["cost"]["providers"].as_array().unwrap();
    assert_eq!(providers[0]["provider"], "anthropic-fast");
    assert_eq!(providers[0]["cost"], 2.0);
    assert_eq!(providers[1]["provider"], "local");
    assert_eq!(providers[1]["cost"], Value::Null);
    assert_eq!(providers[1]["input_tokens"], 300);
    assert_eq!(v["quality"]["corrected"], 1);
    assert_eq!(v["stability"]["utterances"], 3);
    // 앞 기간(10-30 ~ 10-31)에는 기간 밖 발화 하나.
    assert_eq!(v["previous"]["summary"]["dictations"], 1);
    assert!(v.get("groups").is_none());
}

/// LLM 시간 백분위에는 LLM 요청을 실제로 보낸 발화만 든다. 체인이 비어(`fallback_no_provider`) 요청 없이 입력한 발화는
/// `llm_ms` 0 으로 기록되지만 「LLM p50 0ms」로 끌어내리지 않는다(stats-dashboard.md 「지표」 속도).
#[test]
fn llm_time_leaves_out_utterances_without_a_request() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    common::settings_db(&data_dir, &[]);
    let store = Store::open(data_dir.join("talkloft.db")).unwrap();
    let device = store.register_device("host").unwrap().id;
    let mut sent = inserted("정리함", "chat");
    sent.llm_provider = Some("anthropic-fast".into());
    sent.llm_ms = Some(900);
    sent.llm_attempts_json = Some(SensitiveText::new(
        r#"[{"provider":"anthropic-fast","outcome":"ok","elapsed_ms":900}]"#,
    ));
    sent.llm_params_json =
        Some(r#"[{"provider":"anthropic-fast","params":{"max_tokens":1024}}]"#.into());
    put(&store, device, sent);
    for _ in 0..2 {
        let mut none = inserted("원문", "chat");
        none.llm_skipped_reason = Some("fallback_no_provider".into());
        none.llm_ms = Some(0);
        none.llm_attempts_json = Some(SensitiveText::new("[]"));
        put(&store, device, none);
    }
    drop(store);

    let v = json_out(&talkloft(&data_dir, &["--json"]));
    assert_eq!(
        v["speed"]["llm_ms"],
        json!({ "n": 1, "p50": 900, "p90": 900 })
    );
    assert_eq!(v["stability"]["llm_called"], 3, "폴백 비율의 분모는 그대로");
    let out = talkloft(&data_dir, &[]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("LLM p50 900ms"), "{}", stdout(&out));
}

#[test]
fn by_profile_and_filters() {
    let f = fixture();
    let v = json_out(&talkloft(
        &f.data_dir,
        &["--since", "2026-11-01", "--by", "profile", "--json"],
    ));
    let keys: Vec<(Option<&str>, i64)> = v["groups"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (g["key"].as_str(), g["dictations"].as_i64().unwrap()))
        .collect();
    // 취소한 발화(프로필 없음)도 칸이 있다 — 토큰·비용은 모든 발화로 센다.
    assert_eq!(keys, vec![(Some("chat"), 1), (Some("code"), 1), (None, 0)]);
    let v = json_out(&talkloft(&f.data_dir, &["--profile", "code", "--json"]));
    assert_eq!(v["summary"]["dictations"], 1);
    assert_eq!(v["filters"]["profile"], "code");
}

#[test]
fn human_output_has_the_summary() {
    let f = fixture();
    let out = talkloft(&f.data_dir, &["--since", "2026-11-01"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("받아쓰기 2회"), "{text}");
    assert!(text.contains("typing_cpm 600"), "{text}");
    assert!(text.contains("단가 없음"), "{text}");
    assert!(
        !text.contains("안녕하세요"),
        "받아쓴 내용은 싣지 않는다: {text}"
    );
}

/// 안정성 줄은 붙여넣기 미확인과 입력하지 못한 발화(`insert_failed`, D-78)를 따로 센다. 입력하지 못한 발화는
/// 받아쓰기 횟수에 들지 않는다.
#[test]
fn stability_line_counts_unconfirmed_and_not_inserted() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    common::settings_db(&data_dir, &[]);
    let store = Store::open(data_dir.join("talkloft.db")).unwrap();
    let device = store.register_device("host").unwrap().id;
    put(&store, device, inserted("넣음", "chat"));
    let mut unconfirmed = inserted("확인 못 함", "chat");
    unconfirmed.status = UtteranceStatus::InsertUnconfirmed;
    put(&store, device, unconfirmed);
    for _ in 0..2 {
        let mut failed = inserted("키보드가 못 넣음", "chat");
        failed.status = UtteranceStatus::InsertFailed;
        put(&store, device, failed);
    }
    drop(store);

    let v = json_out(&talkloft(&data_dir, &["--json"]));
    assert_eq!(v["summary"]["dictations"], 2);
    assert_eq!(v["stability"]["insert_unconfirmed"], 1);
    assert_eq!(v["stability"]["insert_failed"], 2);
    let out = talkloft(&data_dir, &[]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("붙여넣기 미확인 1, 입력하지 못함 2"),
        "{text}"
    );
}

/// 다른 기기에서 받은 기록(재는 값이 빈 행)을 뺀 수(D-82)는 0 이 아닐 때만 텍스트 출력에 한 줄로 보인다.
#[test]
fn received_rows_left_out_of_measured_values_get_one_line() {
    const LINE: &str = "다른 기기에서 받은 기록은 재는 값이 없어 뺐습니다";
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    common::settings_db(&data_dir, &[]);
    let store = Store::open(data_dir.join("talkloft.db")).unwrap();
    let device = store.register_device("host").unwrap().id;
    put(&store, device, inserted("이 기기", "chat"));
    drop(store);
    let text = stdout(&talkloft(&data_dir, &[]));
    assert!(!text.contains(LINE), "뺀 것이 없으면 숨긴다: {text}");

    let store = Store::open(data_dir.join("talkloft.db")).unwrap();
    // 받은 발화: 재는 값(`audio_ms` 등)이 비었다. 하나는 미리보기로 입력됐다.
    for preview in [false, true, true] {
        let mut received = inserted("받은 발화", "chat");
        received.audio_ms = None;
        received.latency_ms = None;
        if preview {
            received.output_mode = Some(talkloft_store::OutputMode::Preview);
        }
        put(&store, device, received);
    }
    drop(store);
    let v = json_out(&talkloft(&data_dir, &["--json"]));
    assert_eq!(v["saved"]["unmeasured"], 3);
    assert_eq!(v["quality"]["preview_unmeasured"], 2);
    let out = talkloft(&data_dir, &[]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains(&format!("{LINE}: 절약한 시간 3건, 미리보기 수정 2건")),
        "{text}"
    );
}

#[test]
fn does_not_write_the_history_db() {
    let f = fixture();
    let db = f.db();
    // 기록 DB 는 읽기 전용으로 연다(`ReadOnlyStore` 에는 쓰기 메서드가 없다). 파일 바이트가 그대로인지 본다 — 쓰기가
    // 끼어들면 닫을 때 WAL 이 본 파일로 옮겨져 바뀐다.
    let before = std::fs::read(&db).unwrap();
    let out = talkloft(&f.data_dir, &["--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let wal = f.data_dir.join("talkloft.db-wal");
    let wal_len = std::fs::metadata(&wal).map(|m| m.len()).unwrap_or(0);
    assert_eq!(wal_len, 0, "WAL 에도 쓴 것이 없다");
    assert_eq!(
        std::fs::read(&db).unwrap(),
        before,
        "기록 DB 파일이 그대로다"
    );
    let conn = rusqlite::Connection::open(&db).unwrap();
    let version: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
}

#[test]
fn failures_leave_stdout_empty() {
    let f = fixture();
    for args in [
        vec!["--since", "yesterday", "--json"],
        vec!["--since", "2026-11-03", "--until", "2026-11-01", "--json"],
    ] {
        let out = talkloft(&f.data_dir, &args);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{args:?}");
        assert!(
            stderr(&out).starts_with("talkloft stats: "),
            "{}",
            stderr(&out)
        );
    }
    let empty = tempfile::tempdir().unwrap();
    let out = talkloft(empty.path(), &["--json"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout(&out), "");
    assert!(stderr(&out).contains("기록 DB"), "{}", stderr(&out));
}
