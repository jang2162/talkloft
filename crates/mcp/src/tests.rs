//! 가짜 백엔드로 프로토콜·도구·확인·가리기를 본다. 실제 실행 파일로 끝까지 도는 시험은 `apps/cli/tests/mcp.rs`.

use std::cell::RefCell;

use serde_json::{Value, json};
use talkloft_core::playground::{ExperimentRequest, TraceFilter};

use crate::{
    Backend, BackendError, BackendResult, Confirmed, Options, PRIVACY_NOTICE, ProposeRequest,
    StatsRequest, serve,
};

const CANARY: &str = "카나리아7f3a 받아쓴 말";

/// 부른 메서드를 적고, 결과에 카나리아를 싣는다.
#[derive(Default)]
struct Fake {
    calls: RefCell<Vec<String>>,
}

impl Fake {
    fn record(&self, call: String) {
        self.calls.borrow_mut().push(call);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

impl Backend for Fake {
    fn list_traces(&self, filter: TraceFilter) -> BackendResult {
        self.record(format!(
            "list_traces limit={} tone={} since={:?}",
            filter.limit, filter.tone_changed, filter.since
        ));
        Ok(
            json!({ "traces": [{ "id": "01J", "status": "inserted", "final_text": CANARY, "latency_ms": 5 }] }),
        )
    }
    fn get_trace(&self, id: &str, prompt: bool) -> BackendResult {
        self.record(format!("get_trace {id} {prompt}"));
        match id {
            "missing" => return Err(BackendError::not_found("발화 `missing` 가 없다")),
            "broken" => return Err("기록 DB: 열 수 없다".to_owned().into()),
            _ => {}
        }
        Ok(json!({
            "id": id,
            "stt": { "provider": "local-whisper", "text": CANARY, "chunks": [{ "text": CANARY, "provider": "p" }] },
            "replace": { "hits": [{ "match": "치환앞b2", "to": "치환뒤b2", "from": CANARY, "start": 3, "end": 6 }], "text": CANARY },
            "llm": { "provider": "local", "raw_output": CANARY, "attempts": [{ "provider": "local", "outcome": "ok" }] },
            "result": { "final_text": CANARY, "tone_shift": "haeyo→hapsyo" },
        }))
    }
    fn diff_trace(&self, id: &str) -> BackendResult {
        self.record(format!("diff_trace {id}"));
        Ok(json!({
            "id": id,
            "stages": [{ "stage": "stt", "text": CANARY }],
            "steps": [{ "from": "stt", "to": "final", "changed": true, "ops": [{ "op": "equal", "text": CANARY }, { "op": "insert", "text": "새 말" }] }],
            "tone": { "shift": null, "ending_changes": 1 },
        }))
    }
    fn get_prompt(&self, profile: Option<&str>, layers: bool) -> BackendResult {
        self.record(format!("get_prompt {profile:?} {layers}"));
        Ok(json!({
            "profile": { "id": profile, "source": "default" },
            "version_id": "sha256:ab",
            "system": CANARY,
            "layers": [{ "layer": "user_rules", "origin": "prompt_rules", "text": CANARY }],
        }))
    }
    fn run_experiment(&self, request: ExperimentRequest, confirm_calls: bool) -> BackendResult {
        self.record(format!(
            "run_experiment {} variants={} yes={confirm_calls}",
            request.kind.as_str(),
            request.variants.len()
        ));
        Ok(json!({
            "run": { "id": "run1", "kind": request.kind.as_str() },
            "variants": request.variants.iter().map(|v| json!({ "name": v.name, "rules": v.rules })).collect::<Vec<_>>(),
            "results": [{ "trace_id": "01J", "input": CANARY, "original": { "final_text": CANARY }, "replay": { "outcome": "llm", "text": CANARY, "raw_output": CANARY } }],
        }))
    }
    fn propose(&self, request: ProposeRequest) -> BackendResult {
        self.record(format!("propose yes={}", request.confirm_calls));
        Ok(json!({
            "proposal": { "id": "p1", "status": "open" },
            "notes": [CANARY],
            "results": [{ "input": CANARY }],
            "settings_preview": settings_preview(),
        }))
    }
    fn apply(&self, _confirmed: Confirmed, proposal_id: &str, force: bool) -> BackendResult {
        self.record(format!("apply {proposal_id} {force}"));
        Ok(json!({
            "proposal": proposal_id,
            "status": "applied",
            "change": change("c1"),
            "prompt_versions": ["sha256:cd"],
            "warnings": diagnostics(),
        }))
    }
    fn rollback(&self, _confirmed: Confirmed, change_id: &str) -> BackendResult {
        self.record(format!("rollback {change_id}"));
        Ok(json!({
            "rolled_back": change_id,
            "preview": settings_preview(),
            "warnings": diagnostics(),
            "written": true,
            "change": change("c2"),
            "prompt_versions": [],
        }))
    }
    fn history(&self, limit: u32) -> BackendResult {
        self.record(format!("history {limit}"));
        Ok(history())
    }
    fn stats(&self, request: StatsRequest) -> BackendResult {
        self.record(format!(
            "stats since={:?} until={:?} by={:?} profile={:?} app={:?}",
            request.since,
            request.until,
            request.group_by.map(|b| b.as_str()),
            request.profile,
            request.app
        ));
        Ok(stats())
    }
}

/// `stats --json` 의 모양. 치환 규칙 `match` 에 카나리아가 있다.
fn stats() -> Value {
    json!({
        "period": { "since": "2026-11-01T00:00:00+09:00", "until": "2026-11-03T00:00:00+09:00", "timezone": "Asia/Seoul", "until_ms": 1 },
        "filters": { "profile": "chat", "app": null },
        "summary": { "dictations": 3, "chars": 40, "cost": [{ "currency": "USD", "amount": 0.5 }] },
        "saved": { "saved_ms": 1000, "formula": "식" },
        "pattern": { "profiles": [{ "key": "chat", "dictations": 3 }], "apps": [{ "key": "com.slack", "dictations": 3 }], "heatmap": [{ "weekday": 1, "hour": 9, "dictations": 3 }] },
        "stability": { "statuses": [{ "key": "inserted", "count": 3 }], "reasons": [{ "key": "fallback_timeout", "count": 1 }] },
        "cost": { "providers": [{ "provider": "anthropic-fast", "model": "claude-haiku", "currency": "USD", "cost": 0.5 }] },
        "dictionary": { "rules": 2, "top": [{ "match": format!("{CANARY} 규칙"), "hits": 4 }], "unused": [format!("{CANARY} 안씀")] },
        "daily": [{ "date": "2026-11-01", "by_profile": [{ "profile_id": "chat", "chars": 40 }] }],
        "by_app_profile": [{ "app_id": "com.slack", "profile_id": "chat", "dictations": 3 }],
        "groups": { "by": "app", "rows": [{ "key": "com.slack", "cost": [{ "currency": "USD", "amount": 0.5 }], "new_field": CANARY }] },
    })
}

/// `settings::preview_json` 의 모양. 용어·치환 규칙 `match` 에 카나리아가 있다.
fn settings_preview() -> Value {
    let none = json!({ "added": [], "changed": [], "removed": [], "reordered": false });
    json!([{
        "part": "dictionary",
        "file": "dictionary.yaml",
        "counts": { "added": 2, "changed": 0, "removed": 0 },
        "reordered": false,
        "keys": { "added": ["examples.ex1"], "changed": [], "removed": [] },
        "profiles": { "added": ["code"], "changed": [], "removed": [], "reordered": false },
        "vocabulary": { "added": [CANARY], "changed": [], "removed": [], "reordered": false },
        "replacements": { "added": [CANARY], "changed": [], "removed": [], "reordered": false },
        "unknown_new_field": CANARY,
    }, {
        "part": "prompt_rules", "file": "prompts/rules.md",
        "counts": { "added": 0, "changed": 1, "removed": 0 }, "reordered": false,
        "keys": { "added": [], "changed": [""], "removed": [] },
        "profiles": none, "vocabulary": none, "replacements": none,
    }])
}

/// `settings::change_json` 의 모양.
fn change(id: &str) -> Value {
    json!({ "id": id, "created_at_ms": 1, "created_at": "2026-11-03 10:00", "source": "agent_apply", "kinds": ["dictionary"] })
}

/// `settings::diagnostics_json` 의 모양. `message` 는 값을 인용할 수 있다.
fn diagnostics() -> Value {
    json!([{ "severity": "warning", "file": "dictionary.yaml", "line": 3, "column": 5, "path": "vocabulary", "message": CANARY }])
}

/// `prompt history --json` 의 모양. 새 필드(`note`)에 카나리아가 있다.
fn history() -> Value {
    json!({
        "changes": [{
            "id": "c1", "created_at_ms": 1, "created_at": "2026-11-03 10:00", "source": "agent_apply",
            "kinds": ["dictionary"], "proposal": "p1", "prompt_versions": ["sha256:cd"], "rollback": true,
            "note": CANARY,
        }],
        "versions": [{ "id": "sha256:cd", "created_at_ms": 1, "source": "agent_apply", "base_version": "v1", "change_id": "c1" }],
    })
}

/// 요청 줄들을 보내고 응답 줄들을 받는다.
fn exchange(backend: &Fake, options: Options, requests: &[Value]) -> Vec<Value> {
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let mut out = Vec::new();
    serve(backend, options, input.as_bytes(), &mut out).unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn init(version: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": version, "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } })
}

fn call(id: i64, name: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": arguments } })
}

#[test]
fn initialize_negotiates_the_version_and_carries_the_privacy_notice() {
    let fake = Fake::default();
    let replies = exchange(
        &fake,
        Options::default(),
        &[
            init("2025-06-18"),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }),
        ],
    );
    // 알림에는 답하지 않는다.
    assert_eq!(replies.len(), 2);
    let result = &replies[0]["result"];
    assert_eq!(result["protocolVersion"], "2025-06-18");
    assert!(
        result["instructions"]
            .as_str()
            .unwrap()
            .contains(PRIVACY_NOTICE)
    );
    assert_eq!(
        replies[1],
        json!({ "jsonrpc": "2.0", "id": 1, "result": {} })
    );

    let unknown = exchange(&fake, Options::default(), &[init("1999-01-01")]);
    assert_eq!(unknown[0]["result"]["protocolVersion"], "2025-11-25");
}

#[test]
fn lists_eleven_tools_and_two_resource_templates() {
    let replies = exchange(
        &Fake::default(),
        Options::default(),
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/templates/list" }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }),
        ],
    );
    let names: Vec<&str> = replies[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "list_traces",
            "get_trace",
            "diff_trace",
            "get_prompt",
            "replay",
            "compare_variants",
            "propose_prompt_change",
            "apply_prompt_change",
            "rollback_prompt",
            "get_stats",
            "list_prompt_history"
        ]
    );
    for tool in replies[0]["result"]["tools"].as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
    }
    let templates: Vec<&str> = replies[1]["result"]["resourceTemplates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["uriTemplate"].as_str().unwrap())
        .collect();
    assert_eq!(
        templates,
        [
            "talkloft://prompt/effective/{profile}",
            "talkloft://trace/{id}"
        ]
    );
    assert_eq!(
        replies[2]["result"]["resources"][0]["uri"],
        "talkloft://prompt/effective"
    );
}

#[test]
fn write_tools_refuse_without_confirm_true_and_never_reach_the_backend() {
    let fake = Fake::default();
    let refused = [
        json!({ "proposal_id": "p1" }),
        json!({ "proposal_id": "p1", "confirm": false }),
        json!({ "proposal_id": "p1", "confirm": "true" }),
        json!({ "proposal_id": "p1", "confirm": 1 }),
    ];
    let mut requests: Vec<Value> = refused
        .iter()
        .enumerate()
        .map(|(n, args)| call(n as i64, "apply_prompt_change", args.clone()))
        .collect();
    requests.push(call(10, "rollback_prompt", json!({ "change_id": "c1" })));
    requests.push(call(
        11,
        "rollback_prompt",
        json!({ "change_id": "c1", "confirm": false }),
    ));
    let replies = exchange(&fake, Options::default(), &requests);
    assert_eq!(replies.len(), 6);
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert!(
            reply["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("confirm: true"),
            "{reply}"
        );
    }
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());

    let replies = exchange(
        &fake,
        Options::default(),
        &[
            call(
                1,
                "apply_prompt_change",
                json!({ "proposal_id": "p1", "confirm": true, "force": true }),
            ),
            call(
                2,
                "rollback_prompt",
                json!({ "change_id": "c1", "confirm": true }),
            ),
        ],
    );
    assert_eq!(replies[0]["result"]["isError"], false);
    assert_eq!(replies[1]["result"]["isError"], false);
    assert_eq!(fake.calls(), ["apply p1 true", "rollback c1"]);
}

#[test]
fn bad_arguments_are_tool_errors_and_unknown_things_are_protocol_errors() {
    let fake = Fake::default();
    let replies = exchange(
        &fake,
        Options::default(),
        &[
            call(1, "get_trace", json!({})),
            call(2, "get_trace", json!({ "id": "x", "promt": true })),
            call(3, "list_traces", json!({ "limit": -1 })),
            call(4, "replay", json!({ "ids": ["not-a-ulid"] })),
            call(
                5,
                "compare_variants",
                json!({ "variants": [{ "styel": "x" }] }),
            ),
            call(
                6,
                "propose_prompt_change",
                json!({ "patch": { "rule": {} } }),
            ),
            call(7, "no_such_tool", json!({})),
            json!({ "jsonrpc": "2.0", "id": 8, "method": "no/such" }),
        ],
    );
    for reply in &replies[..6] {
        assert_eq!(reply["result"]["isError"], true, "{reply}");
    }
    assert!(
        replies[1]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("promt")
    );
    assert_eq!(replies[6]["error"]["code"], -32602);
    assert_eq!(replies[7]["error"]["code"], -32601);
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());

    let mut out = Vec::new();
    serve(
        &fake,
        Options::default(),
        "{not json\n\n".as_bytes(),
        &mut out,
    )
    .unwrap();
    let reply: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(reply["error"]["code"], -32700);
    assert_eq!(reply["id"], Value::Null);
}

#[test]
fn arguments_reach_the_backend_as_core_types() {
    let fake = Fake::default();
    exchange(
        &fake,
        Options::default(),
        &[
            call(
                1,
                "list_traces",
                json!({ "since": "1d", "tone_changed": true, "limit": 5 }),
            ),
            call(
                2,
                "replay",
                json!({ "ids": ["01JAAAAAAAAAAAAAAAAAAAAAAA"], "confirm_calls": true }),
            ),
            call(
                3,
                "compare_variants",
                json!({ "variants": [{}, { "name": "b", "rules_add": ["x"] }], "traces": "limit=3" }),
            ),
            call(
                4,
                "propose_prompt_change",
                json!({ "patch": { "rules": { "add": ["x"] } } }),
            ),
            call(5, "list_prompt_history", json!({})),
            call(
                6,
                "get_prompt",
                json!({ "profile": "code", "layers": true }),
            ),
            call(
                7,
                "get_stats",
                json!({ "since": "30d", "group_by": "provider", "app": "com.slack" }),
            ),
        ],
    );
    assert_eq!(
        fake.calls(),
        [
            "list_traces limit=5 tone=true since=Some(86400s)",
            "run_experiment replay variants=1 yes=true",
            "run_experiment compare variants=2 yes=false",
            "propose yes=false",
            "history 50",
            "get_prompt Some(\"code\") true",
            "stats since=Some(\"30d\") until=None by=Some(\"provider\") profile=None app=Some(\"com.slack\")",
        ]
    );
}

#[test]
fn the_notice_rides_on_the_first_tool_result_only() {
    let replies = exchange(
        &Fake::default(),
        Options::default(),
        &[
            init("2025-06-18"),
            call(1, "list_prompt_history", json!({})),
            call(2, "list_prompt_history", json!({})),
        ],
    );
    let texts = |reply: &Value| -> Vec<String> {
        reply["result"]["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["text"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(texts(&replies[1]).last().unwrap(), PRIVACY_NOTICE);
    assert_eq!(texts(&replies[2]).len(), 1);
    // 2025-06-18 이상이면 구조화된 결과도 싣는다.
    assert_eq!(replies[1]["result"]["structuredContent"], history());
    let old = exchange(
        &Fake::default(),
        Options::default(),
        &[
            init("2025-03-26"),
            call(1, "list_prompt_history", json!({})),
        ],
    );
    assert!(old[1]["result"].get("structuredContent").is_none());
}

#[test]
fn redact_hides_every_body_but_keeps_metadata() {
    let fake = Fake::default();
    let requests = [
        init("2025-06-18"),
        call(1, "list_traces", json!({})),
        call(2, "get_trace", json!({ "id": "01J" })),
        call(3, "diff_trace", json!({ "id": "01J" })),
        call(4, "get_prompt", json!({})),
        call(
            5,
            "replay",
            json!({ "ids": ["01JAAAAAAAAAAAAAAAAAAAAAAA"], "rules": "지침본문x9" }),
        ),
        call(6, "compare_variants", json!({ "variants": [{}] })),
        call(
            7,
            "propose_prompt_change",
            json!({ "patch": { "rules": { "add": ["x"] } } }),
        ),
        json!({ "jsonrpc": "2.0", "id": 8, "method": "resources/read", "params": { "uri": "talkloft://trace/01J" } }),
        json!({ "jsonrpc": "2.0", "id": 9, "method": "resources/read", "params": { "uri": "talkloft://prompt/effective" } }),
        call(
            10,
            "apply_prompt_change",
            json!({ "proposal_id": "p1", "confirm": true }),
        ),
        call(
            11,
            "rollback_prompt",
            json!({ "change_id": "c1", "confirm": true }),
        ),
        call(12, "list_prompt_history", json!({})),
    ];
    let redacted = exchange(&fake, Options { redact: true }, &requests);
    assert_eq!(redacted.len(), requests.len());
    let all = serde_json::to_string(&redacted).unwrap();
    assert!(!all.contains("카나리아"), "{all}");
    assert!(!all.contains("지침본문x9"), "{all}");
    assert!(
        !all.contains("치환앞b2") && !all.contains("치환뒤b2"),
        "{all}"
    );
    let trace = &redacted[2]["result"]["structuredContent"];
    assert_eq!(trace["stt"]["provider"], "local-whisper");
    assert_eq!(trace["result"]["tone_shift"], "haeyo→hapsyo");
    // 치환 적중은 위치만 남는다(`get_prompt` 가 용어를 가리는 것과 같은 쪽).
    assert_eq!(trace["replace"]["hits"][0]["to"]["redacted"], true);
    assert_eq!(trace["replace"]["hits"][0]["start"], 3);
    assert_eq!(
        trace["result"]["final_text"],
        json!({ "redacted": true, "chars": CANARY.chars().count(), "words": 3 })
    );
    // 쓰기·이력 도구도 허용 목록이다: ID·출처·몫 이름·키 경로·개수는 남고 용어·`match`·진단 문구·새 필드는 가려진다.
    let preview = &redacted[7]["result"]["structuredContent"]["settings_preview"][0];
    assert_eq!(preview["part"], "dictionary");
    assert_eq!(preview["vocabulary"]["added"][0]["redacted"], true);
    let applied = &redacted[10]["result"]["structuredContent"];
    assert_eq!(applied["change"]["id"], "c1");
    assert_eq!(applied["prompt_versions"][0], "sha256:cd");
    assert_eq!(applied["warnings"][0]["path"], "vocabulary");
    assert_eq!(applied["warnings"][0]["message"]["redacted"], true);
    let rolled = &redacted[11]["result"]["structuredContent"];
    assert_eq!(rolled["rolled_back"], "c1");
    assert_eq!(rolled["change"]["source"], "agent_apply");
    assert_eq!(rolled["preview"][0]["file"], "dictionary.yaml");
    assert_eq!(rolled["preview"][0]["counts"]["added"], 2);
    assert_eq!(rolled["preview"][0]["keys"]["added"][0], "examples.ex1");
    assert_eq!(rolled["preview"][0]["profiles"]["added"][0], "code");
    assert_eq!(
        rolled["preview"][0]["replacements"]["added"][0]["redacted"],
        true
    );
    assert_eq!(rolled["preview"][1]["keys"]["changed"][0], "");
    let history = &redacted[12]["result"]["structuredContent"];
    assert_eq!(history["changes"][0]["proposal"], "p1");
    assert_eq!(history["changes"][0]["kinds"][0], "dictionary");
    assert_eq!(history["changes"][0]["note"]["redacted"], true);
    assert_eq!(history["versions"][0]["change_id"], "c1");

    let diff = &redacted[3]["result"]["structuredContent"];
    assert_eq!(diff["steps"][0]["ops"][1]["op"], "insert");
    assert_eq!(diff["steps"][0]["ops"][1]["text"]["words"], 2);
    assert!(
        redacted[0]["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("--redact")
    );

    // 가리지 않으면 같은 요청에 본문이 있다(위 단언이 빈 결과로 통과한 것이 아니다).
    let plain = exchange(&Fake::default(), Options::default(), &requests);
    assert!(serde_json::to_string(&plain).unwrap().contains("카나리아"));
    for n in [7, 10, 11, 12] {
        let text = plain[n]["result"]["structuredContent"].to_string();
        assert!(text.contains("카나리아"), "{n}: {text}");
    }
}

#[test]
fn the_notice_rides_on_the_first_result_even_when_it_is_a_resource() {
    let read = |id: i64| json!({ "jsonrpc": "2.0", "id": id, "method": "resources/read", "params": { "uri": "talkloft://trace/01J" } });
    let replies = exchange(
        &Fake::default(),
        Options::default(),
        &[
            init("2025-06-18"),
            read(1),
            read(2),
            call(3, "list_prompt_history", json!({})),
        ],
    );
    let contents = replies[1]["result"]["contents"].as_array().unwrap();
    assert_eq!(contents.len(), 2, "{contents:?}");
    assert_eq!(contents[1]["text"], PRIVACY_NOTICE);
    assert_eq!(contents[1]["uri"], "talkloft://trace/01J");
    assert_eq!(
        replies[2]["result"]["contents"].as_array().unwrap().len(),
        1
    );
    assert_eq!(replies[3]["result"]["content"].as_array().unwrap().len(), 1);
}

#[test]
fn json_rpc_edges_follow_the_spec() {
    let fake = Fake::default();
    let mut out = Vec::new();
    let input = [
        // 클라이언트의 응답: 답하지 않는다.
        r#"{"jsonrpc":"2.0","id":7,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":8,"error":{"code":-1,"message":"x"}}"#,
        // 묶음은 받지 않는다(MCP 2025-06-18): 빈 묶음도, 요청을 담은 묶음도 -32600 하나.
        "[]",
        r#"[{"jsonrpc":"2.0","id":9,"method":"ping"}]"#,
        // 객체가 아닌 메시지, method 도 결과도 없는 객체.
        "1",
        r#"{"jsonrpc":"2.0","id":10}"#,
        // 리소스: 없는 발화는 -32002, 그 밖의 실패는 -32603.
        r#"{"jsonrpc":"2.0","id":11,"method":"resources/read","params":{"uri":"talkloft://trace/missing"}}"#,
        r#"{"jsonrpc":"2.0","id":12,"method":"resources/read","params":{"uri":"talkloft://trace/broken"}}"#,
    ]
    .join("\n");
    serve(&fake, Options::default(), input.as_bytes(), &mut out).unwrap();
    let replies: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let codes: Vec<(Value, i64)> = replies
        .iter()
        .map(|r| (r["id"].clone(), r["error"]["code"].as_i64().unwrap()))
        .collect();
    assert_eq!(
        codes,
        [
            (Value::Null, -32600),
            (Value::Null, -32600),
            (Value::Null, -32600),
            (json!(10), -32600),
            (json!(11), -32002),
            (json!(12), -32603),
        ]
    );
    assert!(
        replies[4]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("missing")
    );
    // 묶음 안의 요청은 처리하지 않았다.
    assert_eq!(
        fake.calls(),
        ["get_trace missing false", "get_trace broken false"]
    );
}

#[test]
fn get_stats_redacts_rule_strings_but_keeps_apps_profiles_and_providers() {
    let requests = [init("2025-06-18"), call(1, "get_stats", json!({}))];
    let redacted = exchange(&Fake::default(), Options { redact: true }, &requests);
    let v = &redacted[1]["result"]["structuredContent"];
    let all = v.to_string();
    assert!(!all.contains("카나리아"), "{all}");
    assert_eq!(v["dictionary"]["top"][0]["match"]["redacted"], true);
    assert_eq!(v["dictionary"]["top"][0]["hits"], 4);
    assert_eq!(v["dictionary"]["unused"][0]["redacted"], true);
    assert_eq!(
        v["groups"]["rows"][0]["new_field"]["redacted"], true,
        "새 필드는 가려진다"
    );
    for (path, expected) in [
        ("/period/timezone", "Asia/Seoul"),
        ("/period/since", "2026-11-01T00:00:00+09:00"),
        ("/filters/profile", "chat"),
        ("/summary/cost/0/currency", "USD"),
        ("/saved/formula", "식"),
        ("/pattern/profiles/0/key", "chat"),
        ("/pattern/apps/0/key", "com.slack"),
        ("/stability/statuses/0/key", "inserted"),
        ("/stability/reasons/0/key", "fallback_timeout"),
        ("/cost/providers/0/provider", "anthropic-fast"),
        ("/cost/providers/0/model", "claude-haiku"),
        ("/daily/0/date", "2026-11-01"),
        ("/daily/0/by_profile/0/profile_id", "chat"),
        ("/by_app_profile/0/app_id", "com.slack"),
        ("/groups/by", "app"),
        ("/groups/rows/0/key", "com.slack"),
        ("/groups/rows/0/cost/0/currency", "USD"),
    ] {
        assert_eq!(v.pointer(path), Some(&json!(expected)), "{path}");
    }
    let plain = exchange(&Fake::default(), Options::default(), &requests);
    assert!(
        plain[1]["result"]["structuredContent"]
            .to_string()
            .contains("카나리아")
    );
}

#[test]
fn get_stats_rejects_unknown_grouping_and_arguments() {
    let fake = Fake::default();
    let replies = exchange(
        &fake,
        Options::default(),
        &[
            call(1, "get_stats", json!({ "group_by": "week" })),
            call(2, "get_stats", json!({ "by": "day" })),
        ],
    );
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], true, "{reply}");
    }
    assert!(fake.calls().is_empty());
}
