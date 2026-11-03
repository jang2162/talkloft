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

fn put(
    store: &Store,
    device: talkloft_store::DeviceId,
    at: i64,
    fields: UtteranceFields,
) -> UtteranceId {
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
    let a = put(&store, device, 0, a);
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
    let b = put(&store, device, 0, b);
    // 취소한 발화와 지운 발화는 사용량에 없다.
    let mut c = UtteranceFields::new(UtteranceStatus::Cancelled);
    c.audio_ms = Some(9_000);
    let c = put(&store, device, 0, c);
    let d = put(&store, device, 0, inserted("지운 것", "chat"));
    assert!(store.delete_utterance(&d).unwrap());
    // 기간 밖(10-30).
    let e = put(&store, device, 0, inserted("기간 밖", "chat"));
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

#[test]
fn does_not_write_the_history_db() {
    let f = fixture();
    let db = f.db();
    // 옛 판처럼 보이게 하면 쓰기 열기는 판을 올리고 백업을 만든다. 읽기 전용 열기는 열지 않고 실패만 한다.
    let before = std::fs::read(&db).unwrap();
    let out = talkloft(&f.data_dir, &["--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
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
    conn.pragma_update(None, "user_version", SCHEMA_VERSION - 1)
        .unwrap();
    drop(conn);
    let old = std::fs::read(&db).unwrap();
    let out = talkloft(&f.data_dir, &["--json"]);
    assert!(!out.status.success());
    assert_eq!(
        std::fs::read(&db).unwrap(),
        old,
        "옛 판 DB 를 올리지 않는다"
    );
    let backups: Vec<_> = std::fs::read_dir(&f.data_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".bak"))
        .collect();
    assert!(backups.is_empty(), "백업을 만들지 않는다");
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
