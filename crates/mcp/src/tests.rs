//! 가짜 백엔드로 프로토콜·도구·확인·가리기를 본다. 실제 실행 파일로 끝까지 도는 시험은 `apps/cli/tests/mcp.rs`.

use std::cell::RefCell;

use serde_json::{Value, json};
use talkloft_core::playground::{ExperimentRequest, TraceFilter};

use crate::{Backend, BackendResult, Confirmed, Options, PRIVACY_NOTICE, ProposeRequest, serve};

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
        Ok(json!({
            "id": id,
            "stt": { "provider": "local-whisper", "text": CANARY, "chunks": [{ "text": CANARY, "provider": "p" }] },
            "replace": { "hits": [{ "match": "리액트", "to": "React", "from": CANARY }], "text": CANARY },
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
        Ok(
            json!({ "proposal": { "id": "p1", "status": "open" }, "notes": [CANARY], "results": [{ "input": CANARY }] }),
        )
    }
    fn apply(&self, _confirmed: Confirmed, proposal_id: &str, force: bool) -> BackendResult {
        self.record(format!("apply {proposal_id} {force}"));
        Ok(json!({ "proposal": proposal_id, "status": "applied" }))
    }
    fn rollback(&self, _confirmed: Confirmed, change_id: &str) -> BackendResult {
        self.record(format!("rollback {change_id}"));
        Ok(json!({ "rolled_back": change_id, "written": true }))
    }
    fn history(&self, limit: u32) -> BackendResult {
        self.record(format!("history {limit}"));
        Ok(json!({ "changes": [], "versions": [] }))
    }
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
fn lists_ten_tools_and_two_resource_templates() {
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
    assert_eq!(
        replies[1]["result"]["structuredContent"],
        json!({ "changes": [], "versions": [] })
    );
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
    ];
    let redacted = exchange(&fake, Options { redact: true }, &requests);
    let all = serde_json::to_string(&redacted).unwrap();
    assert!(!all.contains("카나리아"), "{all}");
    assert!(!all.contains("지침본문x9"), "{all}");
    let trace = &redacted[2]["result"]["structuredContent"];
    assert_eq!(trace["stt"]["provider"], "local-whisper");
    assert_eq!(trace["result"]["tone_shift"], "haeyo→hapsyo");
    assert_eq!(trace["replace"]["hits"][0]["to"], "React");
    assert_eq!(
        trace["result"]["final_text"],
        json!({ "redacted": true, "chars": CANARY.chars().count(), "words": 3 })
    );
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
}
