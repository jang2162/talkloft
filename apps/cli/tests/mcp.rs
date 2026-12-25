//! `talkloft mcp` 를 자식 프로세스로 띄워 JSON-RPC 를 주고받는 시험(playground.md 「MCP 서버」·「안전장치」, D-56 C).
//!
//! 데이터 폴더는 임시 폴더다: 설정 DB 는 `common::settings_db`, 기록 DB 는 시험이 store 로 만든다. LLM 은 가짜
//! OpenAI 호환 서버(wiremock)다. 요청을 모두 쓰고 표준 입력을 닫으면 서버가 차례로 답하고 끝난다.

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use common::Sandbox;
use serde_json::{Value, json};
use talkloft_store::{
    NewUtterance, SensitiveText, Store, UtteranceFields, UtteranceId, UtteranceStatus,
};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// 결과·로그에 나오는지 보는 받아쓴 내용(logging.md 「카나리아」).
const CANARY: &str = "카나리아5c1d";
const INPUT: &str = "카나리아5c1d 리액트에서 유즈 이펙트 의존성 배열 빼먹으면 어떻게 돼요";
const REPLACED: &str = "카나리아5c1d React에서 useEffect 의존성 배열 빼먹으면 어떻게 돼요";
/// 기본 사전이 `리액트`·`유즈 이펙트` 를 영어로 바꾸므로 정리 결과도 영어 용어를 지켜야 출력 검사를 지난다.
const CLEANED: &str = "카나리아5c1d React에서 useEffect 의존성 배열 빼먹으면 어떻게 돼요?";
const DEVICE: &str = "01JAAAAAAAAAAAAAAAAAAAAAAA";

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
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "chatcmpl-1",
                "object": "chat.completion",
                "model": "fake-llm",
                "choices": [{ "index": 0, "message": { "role": "assistant", "content": CLEANED }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 50, "completion_tokens": 20 }
            })))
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
            f.replaced_text = Some(SensitiveText::new(REPLACED));
            f.final_text = Some(SensitiveText::new(CLEANED));
            f.llm_raw_output = Some(SensitiveText::new(CLEANED));
            f.llm_provider = Some("local".to_owned());
            f.tone_shift = Some("haeyo→hapsyo".to_owned());
            f.ending_changes = Some(1);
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

    fn id(&self, n: usize) -> String {
        self.ids[n].to_string()
    }

    /// `talkloft mcp [extra] --data-dir <data>` 에 요청 줄들을 보내고 끝날 때까지 기다린다.
    fn session(&self, extra: &[&str], requests: &[Value]) -> Session {
        let data = self.data();
        let mut child = self
            .sandbox
            .command()
            .arg("mcp")
            .args(extra)
            .args(["--data-dir", data.to_str().unwrap()])
            .current_dir(self.sandbox.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        for request in requests {
            writeln!(stdin, "{request}").unwrap();
        }
        drop(stdin);
        Session(child.wait_with_output().unwrap())
    }

    /// CLI 명령의 `--json` 결과.
    fn cli(&self, args: &[&str]) -> Value {
        let out = self
            .sandbox
            .command()
            .args(args)
            .current_dir(self.sandbox.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    async fn requests(&self) -> usize {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .len()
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

    /// 기록 DB 의 제안 행 상태들.
    fn proposal_statuses(&self) -> Vec<String> {
        let conn = rusqlite::Connection::open_with_flags(
            self.data().join("talkloft.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let mut stmt = conn
            .prepare("SELECT status FROM prompt_proposal ORDER BY created_at")
            .unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }
}

struct Session(Output);

impl Session {
    fn stdout(&self) -> String {
        String::from_utf8(self.0.stdout.clone()).unwrap()
    }

    fn stderr(&self) -> String {
        String::from_utf8(self.0.stderr.clone()).unwrap()
    }

    /// 응답 줄들. 서버는 표준 입력이 닫히면 0 으로 끝난다.
    fn replies(&self) -> Vec<Value> {
        assert!(self.0.status.success(), "stderr: {}", self.stderr());
        self.stdout()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
            .collect()
    }
}

fn init() -> Value {
    json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } } })
}

fn initialized() -> Value {
    json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
}

fn call(id: i64, name: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": arguments } })
}

fn ok(reply: &Value) -> &Value {
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    &reply["result"]["structuredContent"]
}

fn tool_error(reply: &Value) -> String {
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// 로그 폴더의 모든 파일(이름, 내용).
fn log_files(dir: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir.join("logs")).unwrap() {
        let path = entry.unwrap().path();
        out.push((
            path.file_name().unwrap().to_string_lossy().into_owned(),
            String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned(),
        ));
    }
    out
}

#[tokio::test]
async fn stdout_carries_only_protocol_messages() {
    let home = Home::new(2).await;
    let requests = [
        init(),
        initialized(),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        call(2, "list_traces", json!({})),
        call(3, "get_trace", json!({ "id": "not-a-ulid" })),
        // 실험은 예상 호출 수를 표준 오류에 쓴다 — 표준 출력에 섞이면 안 된다.
        call(4, "replay", json!({ "ids": [home.id(0)] })),
        call(5, "replay", json!({ "ids": [home.id(0)], "from": "stt" })),
        json!({ "jsonrpc": "2.0", "id": 6, "method": "resources/read", "params": { "uri": format!("talkloft://trace/{}", home.id(1)) } }),
        json!({ "jsonrpc": "2.0", "id": 7, "method": "no/such" }),
        json!({ "jsonrpc": "2.0", "id": "s8", "method": "ping" }),
    ];
    let session = home.session(&[], &requests);
    let stdout = session.stdout();
    assert!(stdout.ends_with('\n'), "{stdout}");
    let replies = session.replies();
    // 알림을 뺀 요청마다 응답 한 줄, 같은 차례, 그 밖의 줄은 없다.
    let ids: Vec<Value> = replies.iter().map(|r| r["id"].clone()).collect();
    assert_eq!(
        ids,
        [
            json!(0),
            json!(1),
            json!(2),
            json!(3),
            json!(4),
            json!(5),
            json!(6),
            json!(7),
            json!("s8")
        ]
    );
    for reply in &replies {
        assert_eq!(reply["jsonrpc"], "2.0", "{reply}");
        assert!(
            reply.get("result").is_some() != reply.get("error").is_some(),
            "{reply}"
        );
    }
    assert_eq!(ok(&replies[4])["results"][0]["replay"]["outcome"], "llm");
    // 보관 오디오가 없는 트레이스는 STT 를 만들지 않고 건너뛴다.
    assert_eq!(
        ok(&replies[5])["results"][0]["replay"]["reason"],
        "no_audio"
    );
    assert_eq!(replies[7]["error"]["code"], -32601);
    // 안내는 표준 오류로 나갔다.
    let stderr = session.stderr();
    assert!(stderr.contains("예상 LLM 호출 1회"), "{stderr}");
    assert!(stderr.contains("개인정보 안내"), "{stderr}");
}

#[tokio::test]
async fn tool_results_equal_the_cli_json() {
    let home = Home::new(2).await;
    let id = home.id(0);
    let data = home.data();
    let data = data.to_str().unwrap();
    let db = home.data().join("talkloft.db");
    let db = db.to_str().unwrap();
    let replies = home
        .session(
            &[],
            &[
                init(),
                call(1, "list_traces", json!({ "tone_changed": true })),
                call(2, "get_trace", json!({ "id": id, "prompt": true })),
                call(3, "diff_trace", json!({ "id": id })),
                call(4, "get_prompt", json!({ "layers": true })),
                call(5, "list_prompt_history", json!({})),
                json!({ "jsonrpc": "2.0", "id": 6, "method": "resources/read", "params": { "uri": "talkloft://prompt/effective" } }),
            ],
        )
        .replies();
    assert_eq!(
        ok(&replies[1]),
        &home.cli(&["traces", "list", "--tone-changed", "--json", "--db", db])
    );
    assert_eq!(
        ok(&replies[2]),
        &home.cli(&["traces", "show", &id, "--prompt", "--json", "--db", db])
    );
    assert_eq!(
        ok(&replies[3]),
        &home.cli(&["traces", "diff", &id, "--json", "--db", db])
    );
    let prompt = home.cli(&["prompt", "show", "--layers", "--json", "--data-dir", data]);
    assert_eq!(ok(&replies[4]), &prompt);
    assert_eq!(
        ok(&replies[5]),
        &home.cli(&["prompt", "history", "--json", "--data-dir", data])
    );
    let resource: Value = serde_json::from_str(
        replies[6]["result"]["contents"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(resource, prompt);
    // 결과에 받아쓴 내용이 실제로 있다(가리지 않을 때).
    assert_eq!(ok(&replies[2])["result"]["final_text"], CLEANED);
}

#[tokio::test]
async fn write_tools_need_confirm_true() {
    let home = Home::new(2).await;
    let proposed = home
        .session(
            &[],
            &[
                init(),
                call(
                    1,
                    "propose_prompt_change",
                    json!({ "patch": { "rules": { "add": ["Keep every sentence ending."] } } }),
                ),
            ],
        )
        .replies();
    let proposal = ok(&proposed[1])["proposal"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(home.requests().await, 4);
    let before = home.settings_bytes();

    let refused = home
        .session(
            &[],
            &[
                init(),
                call(2, "apply_prompt_change", json!({ "proposal_id": proposal })),
                call(
                    3,
                    "apply_prompt_change",
                    json!({ "proposal_id": proposal, "confirm": "true" }),
                ),
                call(
                    4,
                    "apply_prompt_change",
                    json!({ "proposal_id": proposal, "confirm": false }),
                ),
            ],
        )
        .replies();
    for reply in &refused[1..] {
        assert!(tool_error(reply).contains("confirm: true"), "{reply}");
    }
    assert_eq!(
        home.settings_bytes(),
        before,
        "거부는 설정 DB 에 쓰지 않는다"
    );
    assert_eq!(home.proposal_statuses(), ["open"]);

    let applied = home
        .session(
            &[],
            &[
                init(),
                call(
                    5,
                    "apply_prompt_change",
                    json!({ "proposal_id": proposal, "confirm": true }),
                ),
            ],
        )
        .replies();
    let applied = ok(&applied[1]);
    assert_eq!(applied["status"], "applied");
    assert_eq!(applied["change"]["source"], "agent_apply");
    assert_eq!(home.proposal_statuses(), ["applied"]);
    let change = applied["change"]["id"].as_str().unwrap().to_owned();
    let after_apply = home.settings_bytes();
    assert_ne!(after_apply, before);

    let rollback = home
        .session(
            &[],
            &[
                init(),
                call(6, "rollback_prompt", json!({ "change_id": change })),
                call(
                    7,
                    "rollback_prompt",
                    json!({ "change_id": change, "confirm": true }),
                ),
            ],
        )
        .replies();
    assert!(tool_error(&rollback[1]).contains("confirm: true"));
    let rolled = ok(&rollback[2]);
    assert_eq!(rolled["written"], true);
    assert_eq!(rolled["change"]["source"], "undo");
}

#[tokio::test]
async fn over_one_hundred_calls_need_confirm_calls_and_nothing_runs_without_it() {
    let home = Home::new(101).await;
    let ids: Vec<String> = (0..101).map(|n| home.id(n)).collect();
    let replies = home
        .session(
            &[],
            &[
                init(),
                call(1, "replay", json!({ "ids": ids })),
                call(
                    2,
                    "compare_variants",
                    json!({ "variants": [{}], "traces": "limit=101" }),
                ),
                // 회귀 확인은 변경 전·후 두 변형이라 51개면 102회다.
                call(
                    3,
                    "propose_prompt_change",
                    json!({ "patch": { "rules": { "add": ["x"] } }, "traces": "limit=51" }),
                ),
            ],
        )
        .replies();
    for reply in &replies[1..] {
        let text = tool_error(reply);
        assert!(text.contains("confirm_calls: true"), "{text}");
        assert!(text.contains("아무것도 부르지 않았습니다"), "{text}");
    }
    assert_eq!(home.requests().await, 0, "확인 없이 제공자를 부르지 않는다");
    // 회귀 확인을 돌리지 못했으니 제안도 없다.
    assert!(home.proposal_statuses().is_empty());

    let confirmed = home
        .session(
            &[],
            &[
                init(),
                call(4, "replay", json!({ "ids": ids, "confirm_calls": true })),
            ],
        )
        .replies();
    assert_eq!(ok(&confirmed[1])["run"]["estimated_calls"], 101);
    assert_eq!(home.requests().await, 101);
}

#[tokio::test]
async fn redact_sends_lengths_instead_of_bodies() {
    let home = Home::new(2).await;
    let id = home.id(0);
    let requests = [
        init(),
        call(1, "list_traces", json!({})),
        call(2, "get_trace", json!({ "id": id, "prompt": true })),
        call(3, "diff_trace", json!({ "id": id })),
        call(4, "get_prompt", json!({ "layers": true })),
        call(5, "replay", json!({ "ids": [id] })),
        call(
            6,
            "compare_variants",
            json!({ "variants": [{}], "traces": id }),
        ),
        call(
            7,
            "propose_prompt_change",
            json!({ "patch": { "rules": { "add": ["Keep every sentence ending."] } }, "traces": id }),
        ),
        json!({ "jsonrpc": "2.0", "id": 8, "method": "resources/read", "params": { "uri": format!("talkloft://trace/{id}") } }),
    ];
    let session = home.session(&["--redact"], &requests);
    let replies = session.replies();
    let stdout = session.stdout();
    assert!(!stdout.contains(CANARY), "{stdout}");
    assert!(!stdout.contains("useEffect"), "{stdout}");
    for reply in &replies[1..8] {
        ok(reply);
    }
    let trace = ok(&replies[2]);
    assert_eq!(trace["llm"]["provider"], "local");
    assert_eq!(trace["result"]["tone_shift"], "haeyo→hapsyo");
    assert_eq!(trace["result"]["final_text"]["redacted"], true);
    assert_eq!(
        trace["result"]["final_text"]["chars"],
        CLEANED.chars().count()
    );
    let replay = ok(&replies[5]);
    assert_eq!(replay["results"][0]["replay"]["outcome"], "llm");
    assert_eq!(replay["results"][0]["replay"]["text"]["redacted"], true);

    // 같은 요청을 가리지 않으면 본문이 있다(위 단언이 빈 결과로 통과한 것이 아니다).
    let plain = home.session(&[], &requests).stdout();
    assert!(plain.contains(CANARY));
}

/// 리뷰 중요 1의 재현: 용어·치환 규칙을 더하는 제안 → 적용 → 되돌리기를 `--redact` 로 부르면, 제안의
/// `settings_preview` 와 되돌리기의 `preview` 에 그 문자열이 나가지 않는다(`get_prompt` 가 용어를 가리는 것과 같다).
#[tokio::test]
async fn redact_covers_the_write_and_history_tools() {
    const TERM: &str = "Kanariya9e4Term";
    const MATCH: &str = "카나리아매치9e4";
    let home = Home::new(1).await;
    let id = home.id(0);
    let redacted = |requests: &[Value]| {
        let session = home.session(&["--redact"], requests);
        let replies = session.replies();
        let stdout = session.stdout();
        assert!(!stdout.contains(TERM), "{stdout}");
        assert!(!stdout.contains(MATCH), "{stdout}");
        replies
    };
    let patch = json!({ "dictionary": {
        "vocabulary": { "add": [TERM] },
        "replacements": { "add": [{ "match": MATCH, "to": "Kanariya" }] },
    } });
    let proposed = redacted(&[
        init(),
        call(
            1,
            "propose_prompt_change",
            json!({ "patch": patch, "traces": id }),
        ),
    ]);
    let proposed = ok(&proposed[1]);
    let preview = &proposed["settings_preview"][0];
    assert_eq!(preview["part"], "dictionary");
    assert_eq!(preview["vocabulary"]["added"][0]["redacted"], true);
    assert_eq!(preview["replacements"]["added"][0]["redacted"], true);
    let proposal = proposed["proposal"]["id"].as_str().unwrap().to_owned();

    let applied = redacted(&[
        init(),
        call(
            2,
            "apply_prompt_change",
            json!({ "proposal_id": proposal, "confirm": true }),
        ),
    ]);
    let applied = ok(&applied[1]);
    assert_eq!(applied["proposal"], proposal.as_str());
    assert_eq!(applied["change"]["source"], "agent_apply");
    let change = applied["change"]["id"].as_str().unwrap().to_owned();

    let rolled = redacted(&[
        init(),
        call(
            3,
            "rollback_prompt",
            json!({ "change_id": change, "confirm": true }),
        ),
        call(4, "list_prompt_history", json!({})),
    ]);
    let rollback = ok(&rolled[1]);
    assert_eq!(rollback["rolled_back"], change.as_str());
    assert_eq!(rollback["written"], true);
    let preview = &rollback["preview"][0];
    assert_eq!(preview["file"], "dictionary.yaml");
    assert_eq!(preview["counts"]["removed"], 2);
    assert_eq!(preview["vocabulary"]["removed"][0]["redacted"], true);
    assert_eq!(preview["replacements"]["removed"][0]["redacted"], true);
    let history = ok(&rolled[2]);
    assert_eq!(history["changes"][1]["id"], change.as_str());
    assert_eq!(history["changes"][1]["proposal"], proposal.as_str());
}

/// 없는 발화·프로필 리소스는 MCP 의 「리소스 없음」(`-32002`)이다.
#[tokio::test]
async fn a_missing_trace_or_profile_resource_is_not_found() {
    let home = Home::new(0).await;
    let missing = UtteranceId::new().to_string();
    let read = |id: i64, uri: String| json!({ "jsonrpc": "2.0", "id": id, "method": "resources/read", "params": { "uri": uri } });
    let replies = home
        .session(
            &[],
            &[
                init(),
                read(1, format!("talkloft://trace/{missing}")),
                read(2, "talkloft://prompt/effective/no-such-profile".to_owned()),
                read(3, "talkloft://prompt/effective".to_owned()),
            ],
        )
        .replies();
    assert_eq!(replies[1]["error"]["code"], -32002, "{}", replies[1]);
    assert!(
        replies[1]["error"]["message"]
            .as_str()
            .unwrap()
            .contains(&missing)
    );
    assert_eq!(replies[2]["error"]["code"], -32002, "{}", replies[2]);
    assert!(replies[3].get("result").is_some(), "{}", replies[3]);
}

#[tokio::test]
async fn logs_go_to_the_mcp_file_without_content() {
    let home = Home::new(2).await;
    let id = home.id(0);
    let session = home.session(
        &["--redact", "-v"],
        &[
            init(),
            call(1, "get_trace", json!({ "id": id, "prompt": true })),
            call(2, "replay", json!({ "ids": [id], "rules": CANARY })),
            call(
                3,
                "propose_prompt_change",
                json!({ "patch": { "rules": { "add": [CANARY] } }, "traces": id }),
            ),
            call(4, "list_traces", json!({ "profile": CANARY })),
        ],
    );
    session.replies();
    let files = log_files(&home.data());
    assert!(
        files.iter().any(|(name, text)| name.starts_with("mcp-")
            && text.contains("mcp tool call")
            && text.contains("propose_prompt_change")),
        "{files:?}"
    );
    for (name, text) in &files {
        assert!(!text.contains(CANARY), "{name}: {text}");
    }
    // `mcp` 는 `--verbose` 여도 표준 오류에 로그를 내지 않는다(안내 한 줄과 실험 안내만).
    assert!(!session.stderr().contains("mcp tool call"));
}

#[tokio::test]
async fn get_stats_equals_stats_json_and_redacts_rules() {
    let home = Home::new(2).await;
    common::put_phase1_dictionary(&home.data());
    let data = home.data();
    let data = data.to_str().unwrap();
    // 기간을 날짜로 고정해 두 실행의 「지금」이 달라도 같은 값이 나오게 한다(자식 프로세스는 같은 시간대를 쓴다).
    let today = jiff::Zoned::now().date();
    let since = today.yesterday().unwrap().to_string();
    let until = today.tomorrow().unwrap().to_string();
    let args = json!({ "since": since, "until": until, "group_by": "provider" });
    let replies = home
        .session(&[], &[init(), call(1, "get_stats", args.clone())])
        .replies();
    let cli = home.cli(&[
        "stats",
        "--since",
        &since,
        "--until",
        &until,
        "--by",
        "provider",
        "--json",
        "--data-dir",
        data,
    ]);
    assert_eq!(ok(&replies[1]), &cli);
    assert_eq!(cli["summary"]["dictations"], 2);
    assert_eq!(cli["groups"]["rows"][0]["key"], "local");
    let redacted = home
        .session(&["--redact"], &[init(), call(1, "get_stats", args)])
        .replies();
    let v = ok(&redacted[1]);
    assert_eq!(v["pattern"]["profiles"].as_array().unwrap().len(), 1);
    assert_eq!(v["groups"]["rows"][0]["key"], "local");
    assert!(!v.to_string().contains(CANARY));
    // 기본 사전의 치환 규칙(`리액트` 등)은 이번 기록에 맞지 않아 안 쓰인 규칙으로 나온다 — 규칙 문자열은 가린다.
    let unused = v["dictionary"]["unused"].as_array().unwrap();
    assert!(!unused.is_empty());
    assert!(unused.iter().all(|u| u["redacted"] == true), "{unused:?}");
}
