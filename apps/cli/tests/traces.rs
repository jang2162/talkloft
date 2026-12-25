//! `talkloft traces` 를 실행 파일로 끝까지 돌리는 시험. 임시 DB 에 store API 로 기록을 써 넣고 읽는다.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::Sandbox;
use serde_json::Value;
use talkloft_store::{
    CorrectionSource, Device, NewCorrection, NewPromptVersion, NewUtterance, OutputMode,
    PromptVersionId, PromptVersionSource, SCHEMA_VERSION, SensitiveText, Store, Utterance,
    UtteranceFields, UtteranceId, UtteranceMode, UtteranceStatus,
};

const DAY_MS: i64 = 86_400_000;

fn talkloft(db: &Path, args: &[&str]) -> Output {
    let sandbox = Sandbox::new();
    sandbox
        .command()
        .arg("traces")
        .args(args)
        .arg("--db")
        .arg(db)
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

/// 표준 출력 전체가 JSON 값 하나여야 한다(규칙 13).
fn json(o: &Output) -> Value {
    assert!(o.status.success(), "stderr: {}", stderr(o));
    serde_json::from_str(&stdout(o)).unwrap_or_else(|e| panic!("{e}: {}", stdout(o)))
}

fn t(s: &str) -> Option<SensitiveText> {
    Some(SensitiveText::new(s))
}

/// 기록 하나를 써 넣는다. 시각은 저장소가 지금으로 채운다.
fn insert(store: &Store, device: &Device, fields: UtteranceFields) -> Utterance {
    store
        .insert_utterance(&NewUtterance {
            id: UtteranceId::new(),
            device_id: device.id,
            fields,
        })
        .unwrap()
}

struct Fixture {
    _dir: tempfile::TempDir,
    db: PathBuf,
    /// 말투가 바뀌고 수정이 달린, 모든 단계를 거친 발화.
    full: Utterance,
    /// LLM 이 타임아웃으로 폴백해 STT 결과를 그대로 넣은 발화(사흘 전).
    fallback: Utterance,
    /// 취소된 발화. 최종 텍스트가 없다.
    cancelled: Utterance,
    /// 지운 발화(톰스톤).
    deleted: Utterance,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("talkloft.db");
    let store = Store::open(&db).unwrap();
    let device = store.register_device("host").unwrap();
    let pv = store
        .save_prompt_version(&NewPromptVersion {
            id: PromptVersionId::new("sha256:pv1"),
            device_id: device.id,
            base_version: "cleanup-v1".into(),
            system_text: SensitiveText::new("SYSTEM-PROMPT-본문"),
            layers_json: SensitiveText::new(r#"{"rules":"어미 유지"}"#),
            source: PromptVersionSource::AppUpdate,
        })
        .unwrap();

    let mut f = UtteranceFields::new(UtteranceStatus::Inserted);
    f.profile_id = Some("messenger".into());
    f.app_id = Some("com.tinyspeck.slackmacgap".into());
    f.stt_provider = Some("local-qwen".into());
    f.llm_provider = Some("anthropic-fast".into());
    f.latency_ms = Some(1_200);
    f.raw_text = t("서버 리액트 배포했어");
    f.replaced_text = t("서버 React 배포했어");
    f.final_text = t("서버 React 배포했습니다.");
    f.tone_shift = Some("hae→hapsyo".into());
    f.ending_changes = Some(1);
    let fallback = insert(&store, &device, f);

    let full = insert(&store, &device, {
        let mut f = UtteranceFields::new(UtteranceStatus::Inserted);
        f.app_id = Some("com.tinyspeck.slackmacgap".into());
        f.profile_id = Some("messenger".into());
        f.language = Some("ko".into());
        f.input_device = Some("MacBook Pro Microphone".into());
        f.mode = Some(UtteranceMode::Dictate);
        f.output_mode = Some(OutputMode::Auto);
        f.audio_ms = Some(3_400);
        f.stt_provider = Some("local-qwen".into());
        f.stt_model = Some("qwen3-asr-0.6b".into());
        f.stt_tail_ms = Some(310);
        f.chunk_count = Some(2);
        f.chunks_json = t(
            r#"[{"start_ms":0,"end_ms":1500,"text":"CHUNK-ONE 그거","stt_ms":200,"context_prompt":null,"provider":"local-qwen","model":"qwen3-asr-0.6b"},{"start_ms":1500,"end_ms":3400,"text":"내가 어제 고쳤거든요","stt_ms":180,"context_prompt":"CTX-PROMPT","provider":"local-qwen","model":"qwen3-asr-0.6b"}]"#,
        );
        f.stt_params_json = Some(
            r#"{"model":"qwen3-asr-0.6b","language":"ko","vocabulary_len":3,"vocabulary_hash":"fnv1a64:00ff","failed_attempts":[]}"#.into(),
        );
        f.raw_text = t("아 그거 리액트 어제 고쳤거든요");
        f.dictionary_hits_json =
            t(r#"[{"match":"리액트","to":"React","start":5,"end":8,"from":"리액트"}]"#);
        f.replaced_text = t("아 그거 React 어제 고쳤거든요");
        f.llm_provider = Some("anthropic-fast".into());
        f.llm_model = Some("claude-haiku".into());
        f.llm_ms = Some(420);
        f.llm_input_tokens = Some(512);
        f.llm_output_tokens = Some(24);
        f.llm_attempts_json =
            t(r#"[{"provider":"anthropic-fast","outcome":"ok","elapsed_ms":420}]"#);
        f.llm_params_json = Some(r#"{"temperature":0.0,"max_output_tokens":256}"#.into());
        f.prompt_version_id = Some(pv.id.clone());
        f.fewshot_ids = Some(r#"["ex-01"]"#.into());
        f.llm_raw_output = t("LLM-RAW 아 그거 React 어제 고쳤습니다.");
        f.guard_json = t(r#"{"length_ratio":{"value":1.1,"ok":true}}"#);
        f.final_text = t("아, 그거 React 어제 고쳤습니다.");
        f.latency_ms = Some(900);
        f.tone_shift = Some("haeyo→hapsyo".into());
        f.ending_changes = Some(1);
        f
    });
    store
        .add_correction(&NewCorrection {
            utterance_id: full.id,
            device_id: device.id,
            corrected_text: SensitiveText::new("아, 그거 React 어제 고쳤거든요."),
            source: CorrectionSource::HistoryEdit,
            edit_ops_json: None,
            use_as_example: true,
        })
        .unwrap();

    let cancelled = insert(&store, &device, {
        let mut f = UtteranceFields::new(UtteranceStatus::Cancelled);
        f.profile_id = Some("terminal".into());
        f.raw_text = t("취소한 말");
        f
    });
    let deleted = insert(&store, &device, {
        let mut f = UtteranceFields::new(UtteranceStatus::Inserted);
        f.profile_id = Some("messenger".into());
        f.final_text = t("DELETED-TEXT");
        f
    });
    assert!(store.delete_utterance(&deleted.id).unwrap());

    // 폴백 발화를 사흘 전으로 옮긴다. 저장소 API 는 시각을 지금으로만 쓴다.
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute(
        "UPDATE utterance SET created_at = created_at - ?1, llm_skipped_reason = 'fallback_timeout', \
         llm_attempts_json = '[{\"provider\":\"anthropic-fast\",\"outcome\":\"Timeout\",\"elapsed_ms\":3000}]' \
         WHERE id = ?2",
        rusqlite::params![3 * DAY_MS, fallback.id.to_string()],
    )
    .unwrap();
    drop(conn);
    drop(store);

    Fixture {
        _dir: dir,
        db,
        full,
        fallback,
        cancelled,
        deleted,
    }
}

fn ids(list: &Value) -> Vec<String> {
    list["traces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn list_json_is_newest_first_without_tombstones() {
    let fx = fixture();
    let list = json(&talkloft(&fx.db, &["list", "--json"]));
    assert_eq!(
        ids(&list),
        [&fx.cancelled, &fx.full, &fx.fallback].map(|u| u.id.to_string())
    );
    assert!(!stdout(&talkloft(&fx.db, &["list", "--json"])).contains(&fx.deleted.id.to_string()));

    let full = &list["traces"][1];
    assert_eq!(full["profile_id"], "messenger");
    assert_eq!(full["app_id"], "com.tinyspeck.slackmacgap");
    assert_eq!(full["status"], "inserted");
    assert_eq!(full["stt_provider"], "local-qwen");
    assert_eq!(full["llm_provider"], "anthropic-fast");
    assert_eq!(full["latency_ms"], 900);
    assert_eq!(full["tone_shift"], "haeyo→hapsyo");
    assert_eq!(full["ending_changes"], 1);
    assert_eq!(full["corrected"], true);
    assert_eq!(full["fallback"], false);
    assert_eq!(full["final_text"], "아, 그거 React 어제 고쳤습니다.");
    assert_eq!(full["corrected_text"], "아, 그거 React 어제 고쳤거든요.");
    assert_eq!(full["created_at_ms"], fx.full.created_at.0);
    assert!(full["created_at"].as_str().unwrap().ends_with('Z'));

    let fallback = &list["traces"][2];
    assert_eq!(fallback["fallback"], true);
    assert_eq!(fallback["llm_skipped_reason"], "fallback_timeout");
    assert_eq!(fallback["corrected"], false);
    assert_eq!(fallback["corrected_text"], Value::Null);
}

#[test]
fn list_human_shows_rows_without_tombstones() {
    let fx = fixture();
    let out = talkloft(&fx.db, &["list"]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    for u in [&fx.full, &fx.fallback, &fx.cancelled] {
        assert!(text.contains(&u.id.to_string()), "{text}");
    }
    assert!(!text.contains(&fx.deleted.id.to_string()), "{text}");
    assert!(!text.contains("DELETED-TEXT"), "{text}");
    assert!(text.contains("haeyo→hapsyo"), "{text}");
    assert!(text.contains("com.tinyspeck.slackmacgap"), "{text}");
    assert!(text.contains("900ms"), "{text}");
    // 사용자가 자기 기록을 보는 명령이라 텍스트를 보여 준다.
    assert!(text.contains("아, 그거 React 어제 고쳤거든요."), "{text}");
}

#[test]
fn list_filters() {
    let fx = fixture();
    let run = |args: &[&str]| {
        let mut all = vec!["list", "--json"];
        all.extend_from_slice(args);
        ids(&json(&talkloft(&fx.db, &all)))
    };
    let id = |u: &Utterance| u.id.to_string();
    assert_eq!(run(&["--profile", "terminal"]), [id(&fx.cancelled)]);
    assert_eq!(run(&["--tone-changed"]), [id(&fx.full), id(&fx.fallback)]);
    assert_eq!(run(&["--fallback"]), [id(&fx.fallback)]);
    assert_eq!(run(&["--corrected"]), [id(&fx.full)]);
    assert_eq!(run(&["--limit", "1"]), [id(&fx.cancelled)]);
    assert_eq!(run(&["--since", "1d"]), [id(&fx.cancelled), id(&fx.full)]);
    assert_eq!(run(&["--since", "4d"]).len(), 3);
    assert_eq!(
        run(&["--since", "1d", "--profile", "messenger"]),
        [id(&fx.full)]
    );
    // 거르기 뒤에 개수를 자른다.
    assert_eq!(
        run(&["--profile", "messenger", "--limit", "1"]),
        [id(&fx.full)]
    );
}

#[test]
fn list_rejects_bad_since() {
    let fx = fixture();
    let out = talkloft(&fx.db, &["list", "--since", "yesterday"]);
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("--since"), "{}", stderr(&out));
}

#[test]
fn show_json_has_every_stage() {
    let fx = fixture();
    let id = fx.full.id.to_string();
    let v = json(&talkloft(&fx.db, &["show", &id, "--json"]));
    assert_eq!(v["id"], id.as_str());
    assert_eq!(v["status"], "inserted");
    assert_eq!(v["mode"], "dictate");
    assert_eq!(v["input"]["app_id"], "com.tinyspeck.slackmacgap");
    assert_eq!(v["input"]["profile_id"], "messenger");
    assert_eq!(v["input"]["input_device"], "MacBook Pro Microphone");
    assert_eq!(v["input"]["audio_ms"], 3_400);
    // JSON 열은 문자열이 아니라 값으로 풀어 낸다.
    assert_eq!(v["stt"]["chunks"][1]["context_prompt"], "CTX-PROMPT");
    assert_eq!(v["stt"]["params"]["vocabulary_len"], 3);
    assert_eq!(v["stt"]["text"], "아 그거 리액트 어제 고쳤거든요");
    assert_eq!(v["stt"]["tail_ms"], 310);
    assert_eq!(v["replace"]["hits"][0]["to"], "React");
    assert_eq!(v["replace"]["text"], "아 그거 React 어제 고쳤거든요");
    assert_eq!(v["llm"]["attempts"][0]["outcome"], "ok");
    assert_eq!(v["llm"]["params"]["max_output_tokens"], 256);
    assert_eq!(v["llm"]["prompt_version_id"], "sha256:pv1");
    assert_eq!(v["llm"]["fewshot_ids"][0], "ex-01");
    assert_eq!(
        v["llm"]["raw_output"],
        "LLM-RAW 아 그거 React 어제 고쳤습니다."
    );
    assert_eq!(v["llm"]["guard"]["length_ratio"]["ok"], true);
    assert_eq!(v["llm"]["input_tokens"], 512);
    assert_eq!(v["result"]["final_text"], "아, 그거 React 어제 고쳤습니다.");
    assert_eq!(v["result"]["latency_ms"], 900);
    assert_eq!(v["result"]["tone_shift"], "haeyo→hapsyo");
    assert_eq!(
        v["correction"]["corrected_text"],
        "아, 그거 React 어제 고쳤거든요."
    );
    assert_eq!(v["correction"]["source"], "history_edit");
    assert_eq!(v["correction"]["use_as_example"], true);
    // --prompt 없이는 프롬프트 본문을 싣지 않는다.
    assert!(v["llm"].get("prompt").is_none());
}

#[test]
fn show_prompt_includes_prompt_version() {
    let fx = fixture();
    let id = fx.full.id.to_string();
    let v = json(&talkloft(&fx.db, &["show", &id, "--prompt", "--json"]));
    let p = &v["llm"]["prompt"];
    assert_eq!(p["id"], "sha256:pv1");
    assert_eq!(p["base_version"], "cleanup-v1");
    assert_eq!(p["source"], "app_update");
    assert_eq!(p["system_text"], "SYSTEM-PROMPT-본문");
    assert_eq!(p["layers"]["rules"], "어미 유지");

    let human = stdout(&talkloft(&fx.db, &["show", &id, "--prompt"]));
    assert!(human.contains("SYSTEM-PROMPT-본문"), "{human}");
    let human = stdout(&talkloft(&fx.db, &["show", &id]));
    assert!(!human.contains("SYSTEM-PROMPT-본문"), "{human}");
}

#[test]
fn show_human_walks_every_stage() {
    let fx = fixture();
    let out = talkloft(&fx.db, &["show", &fx.full.id.to_string()]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    for needle in [
        "CHUNK-ONE 그거",
        "CTX-PROMPT",
        "아 그거 리액트 어제 고쳤거든요",
        "리액트 → React",
        "anthropic-fast",
        "claude-haiku",
        "LLM-RAW",
        "length_ratio",
        "아, 그거 React 어제 고쳤습니다.",
        "아, 그거 React 어제 고쳤거든요.",
        "haeyo→hapsyo",
        "sha256:pv1",
    ] {
        assert!(text.contains(needle), "missing {needle:?}:\n{text}");
    }
}

#[test]
fn show_cancelled_without_optional_stages() {
    let fx = fixture();
    let id = fx.cancelled.id.to_string();
    let v = json(&talkloft(&fx.db, &["show", &id, "--json"]));
    assert_eq!(v["status"], "cancelled");
    assert_eq!(v["result"]["final_text"], Value::Null);
    assert_eq!(v["correction"], Value::Null);
    let out = talkloft(&fx.db, &["show", &id]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
}

#[test]
fn show_and_diff_reject_tombstoned_and_unknown_ids() {
    let fx = fixture();
    let unknown = UtteranceId::new().to_string();
    for cmd in ["show", "diff"] {
        for id in [
            fx.deleted.id.to_string(),
            unknown.clone(),
            "not-a-ulid".to_owned(),
        ] {
            for json_flag in [false, true] {
                let mut args = vec![cmd, id.as_str()];
                if json_flag {
                    args.push("--json");
                }
                let out = talkloft(&fx.db, &args);
                assert!(!out.status.success(), "{cmd} {id}");
                assert!(stdout(&out).is_empty(), "{}", stdout(&out));
                assert!(!stderr(&out).contains("DELETED-TEXT"), "{}", stderr(&out));
            }
        }
    }
}

#[test]
fn diff_json_walks_stages() {
    let fx = fixture();
    let id = fx.full.id.to_string();
    let v = json(&talkloft(&fx.db, &["diff", &id, "--json"]));
    let stages: Vec<&str> = v["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["stage"].as_str().unwrap())
        .collect();
    assert_eq!(stages, ["stt", "replaced", "final", "corrected"]);
    assert_eq!(v["tone"]["shift"], "haeyo→hapsyo");
    assert_eq!(v["tone"]["ending_changes"], 1);

    let steps = v["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[0]["from"], "stt");
    assert_eq!(steps[0]["to"], "replaced");
    assert_eq!(
        steps[0]["ops"],
        serde_json::json!([
            {"op": "equal", "text": "아 그거"},
            {"op": "delete", "text": "리액트"},
            {"op": "insert", "text": "React"},
            {"op": "equal", "text": "어제 고쳤거든요"},
        ])
    );
    assert_eq!(steps[0]["changed"], true);
    assert_eq!(
        steps[1]["ops"],
        serde_json::json!([
            {"op": "delete", "text": "아"},
            {"op": "insert", "text": "아,"},
            {"op": "equal", "text": "그거 React 어제"},
            {"op": "delete", "text": "고쳤거든요"},
            {"op": "insert", "text": "고쳤습니다."},
        ])
    );
    assert_eq!(steps[2]["from"], "final");
    assert_eq!(steps[2]["to"], "corrected");
}

#[test]
fn diff_skips_missing_stages() {
    let fx = fixture();
    let v = json(&talkloft(
        &fx.db,
        &["diff", &fx.cancelled.id.to_string(), "--json"],
    ));
    assert_eq!(v["stages"].as_array().unwrap().len(), 1);
    assert_eq!(v["stages"][0]["stage"], "stt");
    assert_eq!(v["steps"].as_array().unwrap().len(), 0);
    assert_eq!(v["tone"]["shift"], Value::Null);
}

#[test]
fn diff_human_marks_word_changes() {
    let fx = fixture();
    let out = talkloft(&fx.db, &["diff", &fx.full.id.to_string()]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("아 그거 [-리액트-]{+React+} 어제 고쳤거든요"),
        "{text}"
    );
    assert!(text.contains("[-고쳤거든요-]{+고쳤습니다.+}"), "{text}");
    assert!(text.contains("haeyo→hapsyo"), "{text}");
}

#[test]
fn reading_leaves_the_db_file_untouched() {
    let fx = fixture();
    let before = (
        std::fs::read(&fx.db).unwrap(),
        std::fs::metadata(&fx.db).unwrap().modified().unwrap(),
    );
    std::thread::sleep(std::time::Duration::from_millis(20));
    let id = fx.full.id.to_string();
    for args in [
        vec!["list", "--json"],
        vec!["show", id.as_str(), "--prompt"],
        vec!["diff", id.as_str()],
    ] {
        assert!(talkloft(&fx.db, &args).status.success());
    }
    let after = (
        std::fs::read(&fx.db).unwrap(),
        std::fs::metadata(&fx.db).unwrap().modified().unwrap(),
    );
    assert!(before == after, "DB file changed");
}

#[test]
fn missing_db_is_an_error_and_not_created() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("talkloft.db");
    let out = talkloft(&db, &["list", "--json"]);
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("talkloft.db"), "{}", stderr(&out));
    assert!(!db.exists());
}

#[test]
fn newer_schema_is_a_clear_error() {
    let fx = fixture();
    let conn = rusqlite::Connection::open(&fx.db).unwrap();
    conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    drop(conn);
    let out = talkloft(&fx.db, &["list"]);
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty());
    let err = stderr(&out);
    assert!(err.contains(&format!("{}", SCHEMA_VERSION + 1)), "{err}");
    assert!(err.contains("newer"), "{err}");
}

#[test]
fn unmigrated_db_is_refused_not_upgraded() {
    // 읽기 전용이 아니라 `Store::open` 으로 열면 마이그레이션이 이 파일에 테이블을 써 넣는다.
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("talkloft.db");
    std::fs::write(&db, b"").unwrap();
    let out = talkloft(&db, &["list", "--json"]);
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("older"), "{}", stderr(&out));
    assert_eq!(std::fs::read(&db).unwrap(), b"");
}

/// 표준 출력을 읽는 쪽이 먼저 닫힌 채로(`| head` 처럼) 돌린다. 출력이 파이프 버퍼(수십 KB)보다
/// 커야 쓰기가 실제로 끊긴다.
fn run_with_closed_stdout(cmd: &mut Command) -> (std::process::ExitStatus, String) {
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    (out.status, String::from_utf8(out.stderr).unwrap())
}

#[test]
fn closed_stdout_ends_quietly() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("talkloft.db");
    let store = Store::open(&db).unwrap();
    let device = store.register_device("host").unwrap();
    let long = "긴 받아쓰기 ".repeat(1_000);
    for _ in 0..200 {
        let mut f = UtteranceFields::new(UtteranceStatus::Inserted);
        f.final_text = t(&long);
        insert(&store, &device, f);
    }
    drop(store);
    for json_flag in [true, false] {
        let sandbox = Sandbox::new();
        let mut cmd = sandbox.command();
        cmd.args(["traces", "list", "--limit", "200", "--db"])
            .arg(&db);
        if json_flag {
            cmd.arg("--json");
        }
        let (status, err) = run_with_closed_stdout(&mut cmd);
        assert_eq!(status.code(), Some(0), "json={json_flag} stderr: {err}");
        assert!(err.is_empty(), "json={json_flag} stderr: {err}");
    }
}

/// 쓰기 권한 없는 폴더의 기록 DB 는 SQLite 의 「쓰려 했다」 대신 할 일을 알린다. 읽기 전용 열기도 WAL 의 `-shm` 을
/// 만들어야 해서 실패한다.
#[cfg(unix)]
#[test]
fn a_db_in_a_read_only_folder_explains_what_to_do() {
    use std::os::unix::fs::PermissionsExt;
    let fx = fixture();
    let dir = fx.db.parent().unwrap().to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    // root 는 권한을 무시한다. 그때는 이 시험이 보는 상황이 생기지 않는다.
    let writable = std::fs::write(dir.join("probe"), b"").is_ok();
    let out = talkloft(&fx.db, &["list", "--json"]);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    if writable {
        eprintln!("권한을 무시하는 사용자라 건너뛴다");
        return;
    }
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty());
    let err = stderr(&out);
    assert!(err.contains("쓰기 권한이 없습니다"), "{err}");
    assert!(err.contains("--db"), "{err}");
    assert!(!err.contains("attempt to write"), "{err}");
}

#[test]
fn diff_human_says_endings_were_not_measured() {
    let fx = fixture();
    let out = talkloft(&fx.db, &["diff", &fx.cancelled.id.to_string()]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("바뀐 종결 어미 재지 않음"), "{text}");
    assert!(!text.contains("-개"), "{text}");
    let out = talkloft(&fx.db, &["diff", &fx.full.id.to_string()]);
    assert!(stdout(&out).contains("개"), "{}", stdout(&out));
}
