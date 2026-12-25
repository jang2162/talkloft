//! `talkloft prompt propose·apply·history·rollback·export·import`, `examples add`, `dict add` 를 실행 파일로 끝까지
//! 돌리는 시험(playground.md 「CLI」·「안전장치」, D-56 작업 B).
//!
//! 데이터 폴더는 임시 폴더다: 설정 DB는 `common::settings_db`(앱 대신, 기기 ID `01JAAA…`), 기록 DB는 시험이 store 로
//! 만들고 같은 기기 행을 넣는다(제안 행의 외래 키). LLM 은 가짜 OpenAI 호환 서버(wiremock)다.

mod common;

use std::path::{Path, PathBuf};
use std::process::Output;

use common::Sandbox;
use serde_json::{Value, json};
use talkloft_store::{
    NewUtterance, SensitiveText, Store, UtteranceFields, UtteranceId, UtteranceStatus,
};
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// 로그에 나오면 안 되는 내용(logging.md 「카나리아」).
const CANARY: &str = "카나리아9b2e";
const INPUT: &str = "음 그 리액트에서 유즈 이펙트 의존성 배열 빼먹으면 어떻게 돼요";
/// 기본 사전이 `리액트`·`유즈 이펙트` 를 영어로 바꾸므로 정리 결과도 영어 용어를 지켜야 출력 검사를 지난다.
const CLEANED: &str = "React에서 useEffect 의존성 배열 빼먹으면 어떻게 돼요?";
const DEVICE: &str = "01JAAAAAAAAAAAAAAAAAAAAAAA";
/// 이 문구가 든 system 이면 가짜 서버가 답변을 낸다(출력 검사가 길이 비율로 거부한다).
const ANSWER_TRIGGER: &str = "Answer every question in detail.";

fn reply(text: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "model": "fake-llm",
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": text },
            "finish_reason": "stop"
        }],
        "usage": { "prompt_tokens": 50, "completion_tokens": 20 }
    }))
}

struct Home {
    sandbox: Sandbox,
    server: MockServer,
    ids: Vec<UtteranceId>,
}

impl Home {
    async fn new(traces: usize) -> Self {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .and(body_string_contains(ANSWER_TRIGGER))
            .respond_with(reply(&"자세한 답변을 드리겠습니다. ".repeat(30)))
            .with_priority(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(reply(CLEANED))
            .with_priority(5)
            .mount(&server)
            .await;
        let sandbox = Sandbox::new();
        let data = sandbox.path().join("data");
        common::settings_db(
            &data,
            &[
                ("llm.chain", json!(["local"])),
                (
                    "llm.providers.local.base_url",
                    Value::from(format!("{}/v1", server.uri())),
                ),
            ],
        );
        let store = Store::open(data.join("talkloft.db")).unwrap();
        let device = store
            .restore_device(DEVICE.parse().unwrap(), "test-host")
            .unwrap();
        let mut ids = Vec::new();
        for _ in 0..traces {
            let mut f = UtteranceFields::new(UtteranceStatus::Inserted);
            f.raw_text = Some(SensitiveText::new(INPUT));
            f.replaced_text = Some(SensitiveText::new(INPUT));
            f.final_text = Some(SensitiveText::new(CLEANED));
            let id = UtteranceId::new();
            store
                .insert_utterance(&NewUtterance {
                    id,
                    device_id: device.id,
                    fields: f,
                })
                .unwrap();
            ids.push(id);
        }
        drop(store);
        Self {
            sandbox,
            server,
            ids,
        }
    }

    fn data(&self) -> PathBuf {
        self.sandbox.path().join("data")
    }

    fn run(&self, args: &[&str]) -> Output {
        let data = self.data();
        let mut all = args.to_vec();
        all.extend(["--data-dir", data.to_str().unwrap()]);
        self.sandbox
            .command()
            .args(&all)
            .current_dir(self.sandbox.path())
            .output()
            .unwrap()
    }

    async fn requests(&self) -> usize {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .len()
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.sandbox.path().join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    /// 설정 DB 파일(`-wal` 포함, 빈 파일 뺌)의 바이트.
    fn settings_bytes(&self) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        for suffix in ["", "-wal"] {
            let name = format!("settings.db{suffix}");
            if let Ok(bytes) = std::fs::read(self.data().join(&name))
                && !bytes.is_empty()
            {
                out.push((name, bytes));
            }
        }
        out
    }

    /// 기록 DB 의 테이블 행 전체(열 값). 제안이 다른 테이블을 건드리지 않았는지 본다.
    fn history_rows(&self, table: &str) -> Vec<String> {
        let conn = rusqlite::Connection::open_with_flags(
            self.data().join("talkloft.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        // `table` 은 이 파일의 상수만 넘긴다.
        let mut stmt = conn
            .prepare(&format!("SELECT * FROM {table} ORDER BY 1"))
            .unwrap();
        let columns = stmt.column_count();
        stmt.query_map([], |row| {
            let mut cells = Vec::with_capacity(columns);
            for i in 0..columns {
                let value: rusqlite::types::Value = row.get(i)?;
                cells.push(format!("{value:?}"));
            }
            Ok(cells.join("|"))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
    }

    fn propose(&self, patch: &str, extra: &[&str]) -> Output {
        let file = self.file("patch.yaml", patch);
        let mut args = vec!["prompt", "propose", file.to_str().unwrap(), "--json"];
        args.extend_from_slice(extra);
        self.run(&args)
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

fn json_of(o: &Output) -> Value {
    assert!(o.status.success(), "stderr: {}", stderr(o));
    serde_json::from_str(&stdout(o)).unwrap_or_else(|e| panic!("{e}: {}", stdout(o)))
}

/// 실패: 종료 코드가 0이 아니고 표준 출력이 비었다(`--json` 이어도). 표준 오류를 돌려준다.
fn failed(o: &Output) -> String {
    assert!(!o.status.success(), "should fail: {}", stdout(o));
    assert_eq!(stdout(o), "", "실패하면 표준 출력은 비어야 한다");
    stderr(o)
}

const TABLES: [&str; 4] = ["device", "utterance", "correction", "prompt_version"];

#[tokio::test]
async fn propose_records_only_a_proposal_and_apply_writes_as_agent_apply() {
    let home = Home::new(2).await;
    let settings_before = home.settings_bytes();
    let rows_before: Vec<_> = TABLES.iter().map(|t| home.history_rows(t)).collect();

    let out = home.propose("rules:\n  add: [Keep every sentence ending.]\n", &[]);
    let json = json_of(&out);
    assert!(
        stderr(&out).contains("예상 LLM 호출 4회"),
        "예상 호출 수는 표준 오류에: {}",
        stderr(&out)
    );
    assert_eq!(home.requests().await, 4);
    let proposal = json["proposal"]["id"].as_str().unwrap().to_owned();
    assert_eq!(json["proposal"]["status"], "open");
    assert_eq!(json["parts"], json!(["prompt_rules"]));
    assert_eq!(json["warnings"], json!([]));
    assert_eq!(json["metrics"]["before"]["llm"], 2);
    assert_eq!(json["metrics"]["after"]["llm"], 2);
    assert_eq!(json["eval_set"]["used"], false);
    assert_eq!(json["settings_preview"][0]["part"], "prompt_rules");
    assert_eq!(json["results"].as_array().unwrap().len(), 4);

    // 제안 행 하나만 늘었다. 설정 DB·기록 DB 의 다른 테이블은 그대로다.
    assert_eq!(home.settings_bytes(), settings_before);
    let rows_after: Vec<_> = TABLES.iter().map(|t| home.history_rows(t)).collect();
    assert_eq!(rows_after, rows_before);
    assert_eq!(home.history_rows("prompt_proposal").len(), 1);

    // 회귀 확인 기록: 머리·결과 4·끝 줄.
    let file = PathBuf::from(json["run"]["file"].as_str().unwrap());
    assert!(file.ends_with(format!(
        "{}-propose.jsonl",
        json["run"]["id"].as_str().unwrap()
    )));
    let lines: Vec<Value> = std::fs::read_to_string(&file)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 6);
    assert_eq!(lines[0]["kind"], "propose");
    assert_eq!(lines[5]["type"], "end");

    // 적용: 쓰기 경로, 변경 기록 출처 agent_apply, 프롬프트 버전 agent_apply.
    let applied = json_of(&home.run(&["prompt", "apply", &proposal, "--json"]));
    assert_eq!(applied["status"], "applied");
    assert_eq!(applied["change"]["source"], "agent_apply");
    assert_eq!(applied["change"]["kinds"], json!(["prompt_rules"]));
    let change = applied["change"]["id"].as_str().unwrap().to_owned();
    assert!(!applied["prompt_versions"].as_array().unwrap().is_empty());
    let versions = home.history_rows("prompt_version");
    assert!(
        versions.iter().all(|v| v.contains("agent_apply")),
        "{versions:?}"
    );
    let shown = json_of(&home.run(&["prompt", "show", "--json"]));
    assert!(
        shown["system"]
            .as_str()
            .unwrap()
            .contains("- Keep every sentence ending."),
        "{shown}"
    );

    // 같은 제안은 두 번 적용하지 않는다.
    let err = failed(&home.run(&["prompt", "apply", &proposal, "--json"]));
    assert!(err.contains("applied"), "{err}");

    // 이력: 변경 기록과 제안·프롬프트 버전.
    let history = json_of(&home.run(&["prompt", "history", "--json"]));
    assert_eq!(history["changes"][0]["id"], change.as_str());
    assert_eq!(history["changes"][0]["proposal"], proposal.as_str());
    assert_eq!(history["changes"][0]["rollback"], true);
    assert_eq!(history["versions"][0]["change_id"], change.as_str());

    // 되돌리기: --yes 없이는 미리보기만.
    let settings_applied = home.settings_bytes();
    let preview = json_of(&home.run(&["prompt", "rollback", &change, "--json"]));
    assert_eq!(preview["written"], false);
    assert_eq!(preview["preview"][0]["part"], "prompt_rules");
    assert_eq!(home.settings_bytes(), settings_applied);
    let rolled = json_of(&home.run(&["prompt", "rollback", &change, "--yes", "--json"]));
    assert_eq!(rolled["written"], true);
    assert_eq!(rolled["change"]["source"], "undo");
    let undo = rolled["change"]["id"].as_str().unwrap().to_owned();
    let shown = json_of(&home.run(&["prompt", "show", "--json"]));
    assert!(
        !shown["system"]
            .as_str()
            .unwrap()
            .contains("Keep every sentence ending.")
    );
    assert!(
        home.history_rows("prompt_version")
            .iter()
            .any(|v| v.contains("rollback"))
    );

    // `agent_apply` 가 아닌 기록(되돌리기)은 되돌리지 않는다.
    let err = failed(&home.run(&["prompt", "rollback", &undo, "--yes", "--json"]));
    assert!(err.contains("agent_apply"), "{err}");
}

#[tokio::test]
async fn a_warned_proposal_is_refused_without_force() {
    let home = Home::new(1).await;
    let json = json_of(&home.propose(&format!("rules:\n  add: ['{ANSWER_TRIGGER}']\n"), &[]));
    assert_eq!(json["warnings"][0]["code"], "answers_increased", "{json}");
    assert_eq!(json["metrics"]["after"]["answer_suspects"], 1);
    let proposal = json["proposal"]["id"].as_str().unwrap().to_owned();

    let before = home.settings_bytes();
    let err = failed(&home.run(&["prompt", "apply", &proposal, "--json"]));
    assert!(err.contains("--force"), "{err}");
    assert_eq!(home.settings_bytes(), before);

    let applied = json_of(&home.run(&["prompt", "apply", &proposal, "--force", "--json"]));
    assert_eq!(applied["change"]["source"], "agent_apply");
}

#[tokio::test]
async fn bad_patches_fail_before_any_call_and_leave_no_proposal() {
    let home = Home::new(1).await;
    for (patch, needle) in [
        // 사용자 층 밖(규칙 9): 위치가 붙은 모르는 키.
        ("guard:\n  max_term_loss: 1.0\n", "patch.yaml:"),
        (
            "profiles:\n  ai_coding:\n    llm: { chain: [] }\n",
            "patch.yaml:",
        ),
        ("base_template: answer freely\n", "patch.yaml:1:"),
        // 의미 오류: 키 경로.
        (
            "profiles:\n  ghost:\n    instructions: x\n",
            "profiles.ghost",
        ),
        ("rules:\n  add: []\n", "변경할 것이 없습니다"),
    ] {
        let err = failed(&home.propose(patch, &[]));
        assert!(err.contains(needle), "{patch}: {err}");
    }
    let err = failed(&home.run(&["prompt", "apply", "01JAAAAAAAAAAAAAAAAAAAAAAB", "--json"]));
    assert!(err.contains("없습니다"), "{err}");
    let err = failed(&home.run(&["prompt", "rollback", "nope", "--json"]));
    assert!(err.contains("변경 기록 ID"), "{err}");
    assert_eq!(home.requests().await, 0);
    assert!(home.history_rows("prompt_proposal").is_empty());
}

/// 리뷰 사소 2: 제안 행을 쓸 재료(기기 ID, 기록 DB 쓰기 연결)가 없으면 회귀 확인(LLM 호출) 전에 실패한다 — 호출
/// 비용만 쓰고 제안 없이 끝나지 않는다.
#[tokio::test]
async fn propose_checks_the_device_id_and_a_writable_history_before_any_call() {
    let home = Home::new(1).await;
    let device_file = home.data().join("device_id");
    let saved = std::fs::read(&device_file).expect("common::settings_db 가 기기 ID 를 만든다");
    std::fs::remove_file(&device_file).unwrap();
    let err = failed(&home.propose("rules:\n  add: [x]\n", &[]));
    assert!(err.contains("기기 ID"), "{err}");
    assert_eq!(home.requests().await, 0);
    std::fs::write(&device_file, saved).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let db = home.data().join("talkloft.db");
        let mode = std::fs::metadata(&db).unwrap().permissions();
        std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o444)).unwrap();
        let err = failed(&home.propose("rules:\n  add: [x]\n", &[]));
        std::fs::set_permissions(&db, mode).unwrap();
        assert!(err.contains("read-only"), "{err}");
        assert_eq!(home.requests().await, 0);
    }
    assert!(home.history_rows("prompt_proposal").is_empty());
}

#[tokio::test]
async fn more_than_100_calls_need_yes() {
    let home = Home::new(51).await;
    let err = failed(&home.propose("rules:\n  add: [x]\n", &["--traces", "limit=51"]));
    assert!(err.contains("102회"), "{err}");
    assert!(err.contains("--yes"), "{err}");
    assert_eq!(home.requests().await, 0);
    assert!(home.history_rows("prompt_proposal").is_empty());
    assert!(!home.data().join("playground").exists());

    let json = json_of(&home.propose("rules:\n  add: [x]\n", &["--traces", "limit=51", "--yes"]));
    assert_eq!(json["run"]["estimated_calls"], 102);
    assert_eq!(home.requests().await, 102);
}

#[tokio::test]
async fn the_answer_trap_items_of_the_eval_set_run_too() {
    let home = Home::new(1).await;
    let item = |id: &str, category: &str, split: &str, verbatim: &str| {
        format!(
            "  - id: {id}\n    category: {category}\n    profile: ai_coding\n    split: {split}\n    audio: {{ builtin: {id}.builtin.wav }}\n    verbatim: \"{verbatim}\"\n    expected: \"{CLEANED}\"\n    terms: [React]\n"
        )
    };
    let manifest = home.file(
        "manifest.yaml",
        &format!(
            "version: 1\nitems:\n{}{}{}",
            item("code-001", "ai_coding_question", "dev", INPUT),
            item("code-002", "ai_coding_question", "holdout", INPUT),
            item("chat-001", "messenger_chat", "dev", INPUT),
        ),
    );
    let json = json_of(&home.propose(
        "rules:\n  add: [x]\n",
        &["--eval-manifest", manifest.to_str().unwrap()],
    ));
    assert_eq!(json["eval_set"]["used"], true);
    assert_eq!(json["eval_set"]["items"], 1);
    assert_eq!(json["run"]["eval_items"], json!(["code-001"]));
    let probe: Vec<&Value> = json["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["eval_item"] == "code-001")
        .collect();
    assert_eq!(probe.len(), 2, "변경 전·후");
    assert_eq!(probe[0]["profile_id"], "ai_coding");
    assert_eq!(probe[0]["original"]["final_text"], CLEANED);
    // 평가 항목은 사전 치환부터 돈다.
    assert!(probe[0]["dictionary_hits"].is_number());
}

#[tokio::test]
async fn examples_add_and_dict_add_go_through_propose_and_apply() {
    let home = Home::new(1).await;
    let trace = home.ids[0].to_string();
    let json = json_of(&home.run(&[
        "examples",
        "add",
        "--from-trace",
        &trace,
        "--output",
        CLEANED,
        "--scope",
        "profile=messenger",
        "--json",
    ]));
    assert_eq!(json["parts"], json!(["prompt_examples"]));
    let proposal = json["proposal"]["id"].as_str().unwrap().to_owned();
    json_of(&home.run(&["prompt", "apply", &proposal, "--json"]));

    let json = json_of(&home.run(&[
        "dict",
        "add",
        "--match",
        "쿠버네티스",
        "--to",
        "Kubernetes",
        "--no-particles",
        "--json",
    ]));
    assert_eq!(json["parts"], json!(["dictionary"]));
    // 회귀 확인은 치환부터 돈다(변경 후 사전으로).
    assert!(json["results"][0]["dictionary_hits"].is_number(), "{json}");
    let proposal = json["proposal"]["id"].as_str().unwrap().to_owned();
    json_of(&home.run(&["prompt", "apply", &proposal, "--json"]));

    let out = home.sandbox.path().join("exported");
    json_of(&home.run(&[
        "settings",
        "export",
        "--output",
        out.to_str().unwrap(),
        "--only",
        "prompt_examples,dictionary",
        "--json",
    ]));
    let examples = std::fs::read_to_string(out.join("prompts/examples.yaml")).unwrap();
    assert!(
        examples.contains(&format!("utterance/{trace}")),
        "{examples}"
    );
    assert!(examples.contains("profile: messenger"), "{examples}");
    let dictionary = std::fs::read_to_string(out.join("dictionary.yaml")).unwrap();
    assert!(dictionary.contains("Kubernetes"), "{dictionary}");
}

#[tokio::test]
async fn prompt_packs_round_trip_through_import() {
    let a = Home::new(1).await;
    let patch = format!(
        "rules:\n  append: \"## 말투\\n- 종결 어미를 바꾸지 말 것\"\nstyles:\n  casual:\n    add: [Keep ~거든요.]\n  terse:\n    base: minimal\n    add: [No periods.]\nprofiles:\n  messenger:\n    instructions: 반말 그대로 {CANARY}\nexamples:\n  add:\n    - {{ id: ex-1, input: 아 그거 고쳤거든, output: 아 그거 고쳤거든. }}\ndictionary:\n  vocabulary: {{ add: [Kubernetes] }}\n"
    );
    let json = json_of(&a.propose(&patch, &[]));
    json_of(&a.run(&[
        "prompt",
        "apply",
        json["proposal"]["id"].as_str().unwrap(),
        "--json",
    ]));
    let pack = a.sandbox.path().join("pack.yaml");
    let exported = json_of(&a.run(&[
        "prompt",
        "export",
        "--output",
        pack.to_str().unwrap(),
        "--json",
    ]));
    assert_eq!(exported["counts"]["styles"], 2);
    assert_eq!(
        exported["counts"]["profiles"], 2,
        "기본 ai_coding 지시문 + messenger"
    );
    let text = std::fs::read_to_string(&pack).unwrap();
    assert!(text.starts_with("# talkloft 프롬프트 팩"), "{text}");
    // 같은 이름 파일이 있으면 쓰지 않는다.
    let err = failed(&a.run(&[
        "prompt",
        "export",
        "--output",
        pack.to_str().unwrap(),
        "--json",
    ]));
    assert!(err.contains("같은 이름"), "{err}");
    assert_eq!(std::fs::read_to_string(&pack).unwrap(), text);

    // 다른 데이터 폴더로 가져오기: 제안(회귀 확인) → 적용하면 같은 팩이 나온다. 없는 프로필은 건너뛴다.
    let b = Home::new(1).await;
    let with_ghost = text.replace("profiles:\n", "profiles:\n  ghost:\n    instructions: x\n");
    let pack_b = b.file("pack.yaml", &with_ghost);
    let imported = json_of(&b.run(&["prompt", "import", pack_b.to_str().unwrap(), "--json"]));
    assert!(
        imported["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().starts_with("profiles.ghost:")),
        "{imported}"
    );
    json_of(&b.run(&[
        "prompt",
        "apply",
        imported["proposal"]["id"].as_str().unwrap(),
        "--json",
    ]));
    let again = b.sandbox.path().join("again.yaml");
    json_of(&b.run(&[
        "prompt",
        "export",
        "--output",
        again.to_str().unwrap(),
        "--json",
    ]));
    assert_eq!(std::fs::read_to_string(&again).unwrap(), text);

    // 이미 같은 사용자 층이면 바뀌는 것이 없다.
    let err = failed(&b.run(&["prompt", "import", again.to_str().unwrap(), "--json"]));
    assert!(err.contains("변경할 것이 없습니다"), "{err}");
}

/// 카나리아: 변경안의 지시문·다시 돌린 결과는 표준 출력·결과 파일·DB 에만 있고 로그(파일·`-v`)에는 없다(D-24).
#[tokio::test]
async fn logs_carry_ids_and_counts_but_no_content() {
    let home = Home::new(1).await;
    let data = home.data();
    let patch = home.file(
        "patch.yaml",
        &format!("rules:\n  add: ['{CANARY} rule']\nprofiles:\n  messenger:\n    instructions: '{CANARY} 지시문'\n"),
    );
    let verbose = |args: &[&str]| {
        let mut all = vec!["-v"];
        all.extend_from_slice(args);
        all.extend(["--data-dir", data.to_str().unwrap()]);
        home.sandbox
            .command()
            .env("TALKLOFT_LOG", "debug")
            .args(&all)
            .current_dir(home.sandbox.path())
            .output()
            .unwrap()
    };
    let out = verbose(&["prompt", "propose", patch.to_str().unwrap(), "--json"]);
    let json = json_of(&out);
    let proposal = json["proposal"]["id"].as_str().unwrap().to_owned();
    // 변경안 본문은 제안 행(기록 DB)에 있다.
    assert!(
        home.history_rows("prompt_proposal")
            .iter()
            .any(|row| row.contains(CANARY))
    );
    let err = stderr(&out);
    assert!(
        err.contains("prompt proposal created"),
        "로그가 실제로 걸렸어야 한다: {err}"
    );
    assert!(err.contains(&proposal), "로그는 제안 ID 를 싣는다: {err}");
    assert!(!err.contains(CANARY), "{err}");

    let out = verbose(&["prompt", "apply", &proposal, "--json"]);
    json_of(&out);
    assert!(stderr(&out).contains("prompt proposal applied"));
    assert!(!stderr(&out).contains(CANARY), "{}", stderr(&out));

    let logs = log_text(&data.join("logs"));
    assert!(logs.contains("prompt proposal created"), "{logs}");
    assert!(!logs.contains(CANARY), "{logs}");
}

fn log_text(dir: &Path) -> String {
    let mut all = String::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        all.push_str(&std::fs::read_to_string(entry.unwrap().path()).unwrap_or_default());
    }
    all
}
