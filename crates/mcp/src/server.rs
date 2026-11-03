//! stdio 위의 JSON-RPC 2.0(MCP stdio 전송): 한 줄에 메시지 하나. 표준 출력에는 응답만 쓴다(규칙 13) — 안내는
//! `initialize` 의 `instructions`·첫 결과(도구·리소스)·표준 오류로, 로그는 `tracing`(부르는 쪽이 파일로 건다)으로 낸다.
//!
//! 요청은 받은 차례대로 하나씩 처리한다. 도구 실행이 동기라 요청 취소(`notifications/cancelled`)는 받기만 한다.
//! 묶음(배열)은 받지 않는다 — MCP `2025-06-18` 부터 빠졌고, 받으면 JSON-RPC 대로 `-32600` 하나로 답한다.

use std::io::{self, BufRead, Write};
use std::time::Instant;

use serde_json::{Value, json};

use crate::backend::Backend;
use crate::redact;
use crate::resources;
use crate::tools;

/// 받는 프로토콜 판(새것부터). 클라이언트가 요청한 판이 여기 있으면 그 판으로, 없으면 맨 앞 판으로 답한다.
pub const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// 프라이버시 안내(playground.md 「안전장치」). 표준 출력은 프로토콜 전용이라 사람에게 닿는 길은 에이전트뿐이다.
pub const PRIVACY_NOTICE: &str = "talkloft 개인정보 안내: 트레이스에는 사용자가 받아쓴 모든 내용이 들어 있다. 이 서버의 도구·리소스 결과는 지금 쓰는 에이전트의 모델 제공자에게 전달된다. 트레이스를 처음 읽기 전에 사용자에게 이 점을 알린다. 본문 대신 길이·차이 위치만 보내려면 `talkloft mcp --redact` 로 연결한다.";

/// `--redact` 로 돌 때의 안내.
pub const REDACTED_NOTICE: &str = "talkloft 개인정보 안내: `--redact` 로 실행 중이다. 받아쓴 본문·프롬프트 본문은 `{\"redacted\": true, \"chars\", \"words\"}` 로 바뀌어 길이와 (diff_trace 에서) 단어 차이의 위치만 보낸다. ID·제공자·모델·말투 변화·수치는 그대로다.";

const WORKFLOW: &str = "작업 순서: 1) list_traces(tone_changed) 나 사용자가 지목한 발화로 불만인 결과를 찾는다. 2) get_trace·diff_trace 로 STT·사전 치환·LLM 중 어느 단계에서 바뀌었는지 가려 사용자에게 설명한다. 3) LLM 단계면 원인 층(기본 스타일 규칙·사용자 지침·예시·모델)을 짚는다(get_prompt). 4) 가장 작은 변경으로 replay·compare_variants 를 문제 트레이스와 최근 정상 트레이스에 돌린다. 5) propose_prompt_change 로 회귀 확인한 제안을 만들고 차이와 결과를 사용자에게 보인다. 6) 사용자가 확인했을 때만 apply_prompt_change(confirm: true). 7) 며칠 뒤 list_traces(since) 로 효과를 보자고 안내한다. STT 오인식은 프롬프트가 아니라 사전 치환(patch 의 dictionary)으로 고친다. 예상 호출 수가 100회를 넘으면 사용자에게 비용을 확인받은 뒤 confirm_calls: true.";

/// 서버 선택.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// 결과의 본문을 길이로 바꾼다(`--redact`).
    pub redact: bool,
}

struct Session<'a, B> {
    backend: &'a B,
    options: Options,
    /// 협상한 프로토콜 판.
    version: &'static str,
    /// 이 세션에서 아직 결과(도구든 리소스든)에 안내를 싣지 않았다.
    notice_pending: bool,
}

/// `input` 이 끝날 때까지 요청을 읽어 `output` 에 답한다. 읽는 쪽이 표준 출력을 닫으면 끝낸다.
pub fn serve<B: Backend>(
    backend: &B,
    options: Options,
    input: impl BufRead,
    mut output: impl Write,
) -> io::Result<()> {
    let mut session = Session {
        backend,
        options,
        version: PROTOCOL_VERSIONS[0],
        notice_pending: true,
    };
    let mut input = input;
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(text) {
            Err(_) => {
                tracing::warn!("mcp: unparsable message");
                Some(error(Value::Null, -32700, "JSON 으로 읽을 수 없다"))
            }
            Ok(Value::Array(_)) => {
                tracing::warn!("mcp: batch refused");
                Some(error(
                    Value::Null,
                    -32600,
                    "묶음(배열)은 받지 않는다(MCP 2025-06-18). 메시지를 한 줄에 하나씩 보낸다",
                ))
            }
            Ok(message) => session.handle(&message),
        };
        if let Some(reply) = reply {
            let mut bytes = serde_json::to_vec(&reply).map_err(io::Error::other)?;
            bytes.push(b'\n');
            match output.write_all(&bytes).and_then(|()| output.flush()) {
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
                other => other?,
            }
        }
    }
}

impl<B: Backend> Session<'_, B> {
    /// 메시지 하나. 알림(`id` 없음)과 응답(`result`·`error` 가 있고 `method` 가 없음)에는 답하지 않는다.
    fn handle(&mut self, message: &Value) -> Option<Value> {
        let Some(object) = message.as_object() else {
            return Some(error(Value::Null, -32600, "요청이 아니다"));
        };
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            if object.contains_key("result") || object.contains_key("error") {
                // 클라이언트의 응답. 우리는 요청을 보내지 않지만, JSON-RPC 는 응답에 답하지 않는다.
                return None;
            }
            let id = object.get("id").cloned().unwrap_or(Value::Null);
            return Some(error(id, -32600, "요청이 아니다"));
        };
        let id = message.get("id")?.clone();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let started = Instant::now();
        let reply = match method {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools::list() })),
            "tools/call" => self.call_tool(&params),
            "resources/list" => Ok(json!({ "resources": resources::list() })),
            "resources/templates/list" => {
                Ok(json!({ "resourceTemplates": resources::templates() }))
            }
            "resources/read" => self.read_resource(&params),
            _ => Err((-32601, format!("모르는 메서드 `{method}`"))),
        };
        tracing::info!(
            method,
            ok = reply.is_ok(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            "mcp request"
        );
        Some(match reply {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, text)) => error(id, code, &text),
        })
    }

    fn initialize(&mut self, params: &Value) -> Value {
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        self.version = PROTOCOL_VERSIONS
            .iter()
            .find(|v| Some(**v) == requested)
            .copied()
            .unwrap_or(PROTOCOL_VERSIONS[0]);
        tracing::info!(
            version = self.version,
            redact = self.options.redact,
            "mcp initialize"
        );
        json!({
            "protocolVersion": self.version,
            "capabilities": {
                "tools": { "listChanged": false },
                "resources": { "subscribe": false, "listChanged": false },
            },
            "serverInfo": { "name": "talkloft", "version": env!("CARGO_PKG_VERSION") },
            "instructions": format!("{}\n\n{WORKFLOW}", self.notice()),
        })
    }

    fn notice(&self) -> &'static str {
        if self.options.redact {
            REDACTED_NOTICE
        } else {
            PRIVACY_NOTICE
        }
    }

    fn call_tool(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((-32602, "`name` 이 없다".to_owned()))?;
        let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
        let started = Instant::now();
        let called = tools::call(self.backend, name, &arguments)
            .ok_or_else(|| (-32602, format!("모르는 도구 `{name}`")))?;
        // 인자·결과 본문은 남기지 않는다(규칙 3). 도구 이름과 결과 종류, 시간만.
        tracing::info!(
            tool = name,
            outcome = called.outcome,
            elapsed_ms = started.elapsed().as_millis() as u64,
            "mcp tool call"
        );
        let mut result = match called.result {
            Ok(value) => {
                let value = if self.options.redact {
                    redact::redact(&value, &called.allowed)
                } else {
                    value
                };
                let mut result = json!({
                    "content": [{ "type": "text", "text": value.to_string() }],
                    "isError": false,
                });
                if self.version >= "2025-06-18" && value.is_object() {
                    result["structuredContent"] = value;
                }
                result
            }
            Err(text) => json!({
                "content": [{ "type": "text", "text": text }],
                "isError": true,
            }),
        };
        if self.take_notice()
            && let Some(content) = result["content"].as_array_mut()
        {
            content.push(json!({ "type": "text", "text": self.notice() }));
        }
        Ok(result)
    }

    /// 이 세션의 첫 결과면 참이고, 그 뒤로는 거짓이다. 에이전트가 첫 상호작용으로 리소스를 문맥에 붙여도 안내가 간다.
    fn take_notice(&mut self) -> bool {
        std::mem::replace(&mut self.notice_pending, false)
    }

    fn read_resource(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .ok_or((-32602, "`uri` 가 없다".to_owned()))?;
        let resource =
            resources::parse(uri).ok_or_else(|| (-32002, format!("모르는 리소스 `{uri}`")))?;
        let (value, allowed) = match &resource {
            resources::Resource::Prompt(profile) => (
                self.backend.get_prompt(profile.as_deref(), true),
                redact::GET_PROMPT,
            ),
            resources::Resource::Trace(id) => {
                (self.backend.get_trace(id, false), redact::GET_TRACE)
            }
        };
        tracing::info!(
            kind = resource.kind(),
            ok = value.is_ok(),
            "mcp resource read"
        );
        // 없는 발화·프로필은 MCP 의 「리소스 없음」, 그 밖의 실패(DB 를 열 수 없음 등)는 내부 오류다.
        let value = value.map_err(|e| (if e.not_found { -32002 } else { -32603 }, e.message))?;
        let value = if self.options.redact {
            redact::redact(&value, allowed)
        } else {
            value
        };
        let mut contents =
            vec![json!({ "uri": uri, "mimeType": "application/json", "text": value.to_string() })];
        if self.take_notice() {
            contents.push(json!({ "uri": uri, "mimeType": "text/plain", "text": self.notice() }));
        }
        Ok(json!({ "contents": contents }))
    }
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
