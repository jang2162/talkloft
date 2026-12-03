//! 도구 11개(playground.md 「MCP 서버」 표): 이름·설명·인자 스키마, 인자 해석, 확인 검사, 가리기 목록.
//!
//! 인자는 엄격히 읽는다: 모르는 인자·타입이 틀린 인자는 도구 오류다. `confirm` 을 `confirmed` 로 잘못 쓴 호출이
//! 조용히 「확인 없음」이 되는 것보다, 무엇이 틀렸는지 알려 에이전트가 고쳐 다시 부르게 한다.

use std::path::PathBuf;

use serde_json::{Map, Value, json};
use talkloft_core::playground::{
    DEFAULT_TRACE_LIMIT, ExperimentKind, ExperimentRequest, Patch, ReplayFrom, TraceFilter,
    TraceQuery, Variant, parse_since,
};

use talkloft_core::stats::GroupBy;

use crate::backend::{Backend, BackendResult, Confirmed, ProposeRequest, StatsRequest};
use crate::redact;

/// 도구 결과. 실패는 `isError` 결과로 돌려 에이전트가 문구를 읽고 고치게 한다.
pub(crate) struct Called {
    pub result: Result<Value, String>,
    /// `--redact` 일 때 남길 문자열 경로. 실패(`Err`)에는 쓰지 않는다 — 실패 문구는 가리지 않는다.
    pub allowed: Vec<&'static str>,
    /// 로그에 남길 결과 종류(본문 없음): `ok`, `error`, `refused_confirm`, `bad_arguments`.
    pub outcome: &'static str,
}

/// `tools/list` 의 `tools`.
pub(crate) fn list() -> Value {
    let confirm_calls = json!({
        "type": "boolean",
        "description": "예상 LLM 호출 수가 한 번에 100회를 넘어도 돌린다(CLI `--yes`). 사용자에게 비용을 확인받은 뒤에만 true 로 준다"
    });
    let from = json!({
        "type": "string",
        "enum": ["llm", "replace", "stt"],
        "description": "어느 단계부터 다시 돌리나. llm(기본): 치환 후 텍스트로 LLM 만. replace: STT 원문에 지금 사전 치환부터. stt: 보관된 오디오(history.keep_recent_audio)로 STT 부터 — replay 만, 오디오가 없는 트레이스는 no_audio 로 건너뛴다"
    });
    let traces_query = json!({
        "type": "string",
        "description": "쉼표로 나눈 발화 ID, 또는 거르기(since=1d, profile=<id>, limit=N, tone-changed, fallback, corrected). 빈 문자열(기본)은 최근 20개"
    });
    let variant = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "name": { "type": "string" },
            "llm": { "description": "정리 체인(llm.providers 의 ID). 문자열 하나나 목록", "anyOf": [{ "type": "string" }, { "type": "array", "items": { "type": "string" } }] },
            "model": { "type": "string", "description": "llm 이 한 칸일 때 그 제공자의 모델" },
            "style": { "type": "string" },
            "rules": { "type": "string", "description": "사용자 공통 지침 전체를 이것으로" },
            "rules_add": { "type": "array", "items": { "type": "string" }, "description": "공통 지침 끝에 더할 줄" },
            "instructions": { "type": "string", "description": "프로필 지시문을 이것으로" }
        }
    });
    json!([
        tool(
            "list_traces",
            "최근 받아쓰기 트레이스 목록(새것부터). `talkloft traces list` 와 같은 결과. 읽기 전용",
            json!({
                "since": { "type": "string", "description": "이 기간 안의 발화만(30m, 12h, 1d, 2w)" },
                "profile": { "type": "string", "description": "이 프로필의 발화만" },
                "tone_changed": { "type": "boolean", "description": "말투 등급이나 종결 어미가 바뀐 발화만" },
                "fallback": { "type": "boolean", "description": "STT·LLM 제공자가 실패해 폴백한 발화만" },
                "corrected": { "type": "boolean", "description": "사용자가 수정한 발화만" },
                "limit": { "type": "integer", "minimum": 0, "description": "최대 개수(거른 뒤에 자른다, 기본 20)" }
            }),
            &[]
        ),
        tool(
            "get_trace",
            "발화 하나의 단계별 상세: STT 모델·원문, 사전 치환, LLM 모델·시도·원본 응답·출력 검사, 최종 결과, 수정. `talkloft traces show` 와 같다. 읽기 전용",
            json!({
                "id": { "type": "string", "description": "발화 ID(ULID)" },
                "prompt": { "type": "boolean", "description": "LLM 에 보낸 프롬프트 버전(system 텍스트와 층)을 함께 싣는다" }
            }),
            &["id"]
        ),
        tool(
            "diff_trace",
            "단계별 텍스트 변화(STT 원문 → 사전 치환 → 최종 → 수정)의 단어 단위 차이와 말투 변화. `talkloft traces diff` 와 같다. 읽기 전용",
            json!({
                "id": { "type": "string", "description": "발화 ID(ULID)" }
            }),
            &["id"]
        ),
        tool(
            "get_prompt",
            "지금 적용되는 정리 프롬프트(system)와 층별 출처. `talkloft prompt show` 와 같다. 읽기 전용",
            json!({
                "profile": { "type": "string", "description": "이 프로필의 프롬프트. 없으면 맞는 앱이 없을 때 앱이 쓰는 프로필" },
                "layers": { "type": "boolean", "description": "층(기본 템플릿·스타일·사용자 지침·용어·프로필 지시문·예시)과 출처를 함께 싣는다" }
            }),
            &[]
        ),
        tool(
            "replay",
            "트레이스를 바꾼 설정으로 다시 돌려 원래 결과와 비교한다. 기록 DB·설정을 바꾸지 않는다(API 호출 비용만, 결과는 데이터 폴더 playground/runs/ 에 남는다). `talkloft replay` 와 같다",
            json!({
                "ids": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "다시 돌릴 발화 ID" },
                "llm": { "type": "string", "description": "정리 체인을 이 제공자 하나로(llm.providers 의 ID)" },
                "model": { "type": "string", "description": "모델 이름(llm 과 함께)" },
                "style": { "type": "string" },
                "rules": { "type": "string", "description": "사용자 공통 지침 전체를 이 본문으로(CLI --rules-file)" },
                "instructions": { "type": "string", "description": "프로필 지시문을 이것으로" },
                "from": from.clone(),
                "confirm_calls": confirm_calls.clone()
            }),
            &["ids"]
        ),
        tool(
            "compare_variants",
            "여러 트레이스 × 여러 변형을 한 번에 다시 돌린 비교표. 부작용은 replay 와 같다. `talkloft compare` 와 같다",
            json!({
                "variants": { "type": "array", "items": variant, "minItems": 1, "description": "변형(compare --variant YAML 과 같은 모양). 빈 객체는 지금 설정 그대로. 이름이 없으면 variant-<n>" },
                "traces": traces_query.clone(),
                "from": from,
                "confirm_calls": confirm_calls.clone()
            }),
            &["variants"]
        ),
        tool(
            "propose_prompt_change",
            "사용자 층 변경안을 검증하고 최근 트레이스·평가 세트 답변 함정으로 변경 전·후를 다시 돌려 회귀 확인한 제안을 만든다. 설정은 바꾸지 않는다(적용은 apply_prompt_change). `talkloft prompt propose` 와 같다",
            json!({
                "patch": { "type": "object", "description": "변경안(patch.yaml 과 같은 모양): rules{add,append}, styles, profiles{<id>:{instructions}}, examples{add}, dictionary{vocabulary{add}, replacements{add}}" },
                "traces": traces_query,
                "eval_manifest": { "type": "string", "description": "평가 세트 매니페스트 경로. 없으면 작업 폴더의 eval/manifest.yaml(저장소에 없는 개인 파일), 그것도 없으면 건너뛴다" },
                "confirm_calls": confirm_calls
            }),
            &["patch"]
        ),
        tool(
            "apply_prompt_change",
            "제안을 적용한다(설정 DB 의 쓰기 경로, 변경 기록 agent_apply). 쓰기 도구다: 사용자가 제안의 차이와 회귀 확인 결과를 보고 확인했을 때만 confirm: true 로 부른다. 회귀 확인 경고가 있는 제안은 force 없이 거부한다. `talkloft prompt apply` 와 같다",
            json!({
                "proposal_id": { "type": "string", "description": "propose_prompt_change 가 낸 제안 ID" },
                "confirm": { "type": "boolean", "description": "사용자 확인을 받았다. true 가 아니면 거부한다" },
                "force": { "type": "boolean", "description": "회귀 확인 경고가 있어도 적용한다(사용자가 경고를 보고 결정했을 때만)" }
            }),
            &["proposal_id", "confirm"]
        ),
        tool(
            "rollback_prompt",
            "에이전트 적용(agent_apply) 기록 하나를 되돌린다(설정 DB 에 쓴다). 쓰기 도구다: 사용자가 확인했을 때만 confirm: true 로 부른다. `talkloft prompt rollback --yes` 와 같다",
            json!({
                "change_id": { "type": "string", "description": "변경 기록 ID(list_prompt_history)" },
                "confirm": { "type": "boolean", "description": "사용자 확인을 받았다. true 가 아니면 거부한다" }
            }),
            &["change_id", "confirm"]
        ),
        tool(
            "get_stats",
            "사용 통계: 사용량·절약한 시간(추정)·사용 패턴·품질·속도·안정성·비용(토큰 × 설정의 단가)·사전 규칙. `talkloft stats` 와 같은 결과. 날짜는 사용자 기기의 로컬 시간대로 나눈다. 읽기 전용",
            json!({
                "since": { "type": "string", "description": "시작: 기간(30m, 12h, 7d, 2w — 지금부터 거슬러) 또는 날짜 YYYY-MM-DD(그날 0시). 없으면 처음부터" },
                "until": { "type": "string", "description": "끝: 기간(지금부터 거슬러) 또는 날짜 YYYY-MM-DD(그날을 포함). 없으면 지금" },
                "group_by": { "type": "string", "enum": ["day", "profile", "app", "provider"], "description": "이렇게 묶은 표(`groups`)를 더한다" },
                "profile": { "type": "string", "description": "이 프로필의 발화만" },
                "app": { "type": "string", "description": "이 앱(macOS 번들 ID, Windows 실행 파일 이름)의 발화만" }
            }),
            &[]
        ),
        tool(
            "list_prompt_history",
            "사용자 층 변경 기록(제안·프롬프트 버전과 함께)과 프롬프트 버전 이력. `talkloft prompt history` 와 같다. 읽기 전용",
            json!({
                "limit": { "type": "integer", "minimum": 0, "description": "보일 프롬프트 버전 수(기본 50)" }
            }),
            &[]
        ),
    ])
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        },
    })
}

/// 도구 하나를 부른다. 모르는 도구는 `None`(JSON-RPC 오류로 돌린다).
pub(crate) fn call<B: Backend>(backend: &B, name: &str, arguments: &Value) -> Option<Called> {
    let empty = Map::new();
    let map = match arguments {
        Value::Object(map) => map,
        Value::Null => &empty,
        _ => {
            return Some(bad("`arguments` 는 객체다".to_owned()));
        }
    };
    let args = Args(map);
    let called = match name {
        "list_traces" => run(
            redact::LIST_TRACES.to_vec(),
            list_traces(&args).map(|filter| backend.list_traces(filter)),
        ),
        "get_trace" => run(
            redact::GET_TRACE.to_vec(),
            args.only(&["id", "prompt"]).and_then(|()| {
                let id = args.required_str("id")?;
                let prompt = args.bool("prompt")?;
                Ok(backend.get_trace(id, prompt))
            }),
        ),
        "diff_trace" => run(
            redact::DIFF_TRACE.to_vec(),
            args.only(&["id"])
                .and_then(|()| Ok(backend.diff_trace(args.required_str("id")?))),
        ),
        "get_prompt" => run(
            redact::GET_PROMPT.to_vec(),
            args.only(&["profile", "layers"]).and_then(|()| {
                let profile = args.str("profile")?;
                let layers = args.bool("layers")?;
                Ok(backend.get_prompt(profile, layers))
            }),
        ),
        "replay" => run(
            redact::experiment(),
            replay(&args).map(|(request, yes)| backend.run_experiment(request, yes)),
        ),
        "compare_variants" => run(
            redact::experiment(),
            compare(&args).map(|(request, yes)| backend.run_experiment(request, yes)),
        ),
        "propose_prompt_change" => run(
            redact::proposal(),
            propose(&args).map(|request| backend.propose(request)),
        ),
        "apply_prompt_change" => {
            let parsed = args
                .only(&["proposal_id", "confirm", "force"])
                .and_then(|()| Ok((args.required_str("proposal_id")?, args.bool("force")?)));
            match parsed {
                Err(message) => bad(message),
                Ok((id, force)) => match confirmed(&args) {
                    Err(refusal) => refusal,
                    Ok(confirmed) => run(redact::apply(), Ok(backend.apply(confirmed, id, force))),
                },
            }
        }
        "rollback_prompt" => {
            let parsed = args
                .only(&["change_id", "confirm"])
                .and_then(|()| args.required_str("change_id"));
            match parsed {
                Err(message) => bad(message),
                Ok(id) => match confirmed(&args) {
                    Err(refusal) => refusal,
                    Ok(confirmed) => run(redact::rollback(), Ok(backend.rollback(confirmed, id))),
                },
            }
        }
        "get_stats" => run(
            redact::GET_STATS.to_vec(),
            stats(&args).map(|request| backend.stats(request)),
        ),
        "list_prompt_history" => run(
            redact::history(),
            args.only(&["limit"]).and_then(|()| {
                let limit = args.u64("limit")?.unwrap_or(50);
                let limit = u32::try_from(limit).map_err(|_| "`limit` 이 너무 크다".to_owned())?;
                Ok(backend.history(limit))
            }),
        ),
        _ => return None,
    };
    Some(called)
}

/// 쓰기 도구의 확인. `confirm` 이 JSON `true` 일 때만 [`Confirmed`] 를 만든다 — `"true"`·`1`·없음은 거부한다.
fn confirmed(args: &Args) -> Result<Confirmed, Called> {
    if args.0.get("confirm") == Some(&Value::Bool(true)) {
        return Ok(Confirmed::new());
    }
    Err(Called {
        result: Err(
            "쓰기 도구는 `confirm: true` 없이는 거부한다(아무것도 바꾸지 않았다). 사용자에게 바뀌는 것(제안의 차이와 회귀 확인 결과, 되돌릴 변경 기록)을 보이고 확인을 받은 뒤 `confirm: true` 로 다시 부른다"
                .to_owned(),
        ),
        allowed: Vec::new(),
        outcome: "refused_confirm",
    })
}

fn run(allowed: Vec<&'static str>, parsed: Result<BackendResult, String>) -> Called {
    match parsed {
        Err(message) => Called {
            result: Err(message),
            allowed,
            outcome: "bad_arguments",
        },
        Ok(result) => Called {
            outcome: if result.is_ok() { "ok" } else { "error" },
            result: result.map_err(|error| error.message),
            allowed,
        },
    }
}

fn bad(message: String) -> Called {
    Called {
        result: Err(message),
        allowed: Vec::new(),
        outcome: "bad_arguments",
    }
}

fn list_traces(args: &Args) -> Result<TraceFilter, String> {
    args.only(&[
        "since",
        "profile",
        "tone_changed",
        "fallback",
        "corrected",
        "limit",
    ])?;
    let since = match args.str("since")? {
        Some(text) => Some(parse_since(text).map_err(|e| format!("`since`: {e}"))?),
        None => None,
    };
    Ok(TraceFilter {
        since,
        profile: args.str("profile")?.map(str::to_owned),
        tone_changed: args.bool("tone_changed")?,
        fallback: args.bool("fallback")?,
        corrected: args.bool("corrected")?,
        limit: match args.u64("limit")? {
            Some(n) => usize::try_from(n).map_err(|_| "`limit` 이 너무 크다".to_owned())?,
            None => DEFAULT_TRACE_LIMIT,
        },
    })
}

fn stats(args: &Args) -> Result<StatsRequest, String> {
    args.only(&["since", "until", "group_by", "profile", "app"])?;
    let owned = |key: &str| args.str(key).map(|v| v.map(str::to_owned));
    Ok(StatsRequest {
        since: owned("since")?,
        until: owned("until")?,
        group_by: args
            .str("group_by")?
            .map(GroupBy::parse)
            .transpose()
            .map_err(|e| format!("`group_by`: {e}"))?,
        profile: owned("profile")?,
        app: owned("app")?,
    })
}

fn replay_from(args: &Args) -> Result<ReplayFrom, String> {
    match args.str("from")? {
        None => Ok(ReplayFrom::Llm),
        Some(text) => ReplayFrom::parse(text)
            .ok_or_else(|| format!("`from`: `{text}` 는 stt, replace, llm 중 하나가 아니다")),
    }
}

fn replay(args: &Args) -> Result<(ExperimentRequest, bool), String> {
    args.only(&[
        "ids",
        "llm",
        "model",
        "style",
        "rules",
        "instructions",
        "from",
        "confirm_calls",
    ])?;
    let raw_ids = args.str_list("ids")?;
    if raw_ids.is_empty() {
        return Err("`ids` 에 발화 ID 를 하나 이상 준다".to_owned());
    }
    let mut ids = Vec::with_capacity(raw_ids.len());
    for id in raw_ids {
        ids.push(
            id.parse()
                .map_err(|e| format!("발화 ID `{id}` 가 ULID 가 아니다: {e}"))?,
        );
    }
    let llm = args.str("llm")?;
    let model = args.str("model")?;
    if model.is_some() && llm.is_none() {
        return Err("`model` 은 `llm` 과 함께 준다".to_owned());
    }
    let variant = Variant {
        name: Some("replay".to_owned()),
        llm: llm.map(|p| vec![p.to_owned()]),
        model: model.map(str::to_owned),
        style: args.str("style")?.map(str::to_owned),
        rules: args.str("rules")?.map(str::to_owned),
        rules_add: Vec::new(),
        instructions: args.str("instructions")?.map(str::to_owned),
    };
    Ok((
        ExperimentRequest {
            kind: ExperimentKind::Replay,
            traces: TraceQuery::Ids(ids),
            variants: vec![variant],
            from: replay_from(args)?,
        },
        args.bool("confirm_calls")?,
    ))
}

fn compare(args: &Args) -> Result<(ExperimentRequest, bool), String> {
    args.only(&["variants", "traces", "from", "confirm_calls"])?;
    let Some(Value::Array(items)) = args.0.get("variants") else {
        return Err("`variants` 는 변형 객체의 배열이다".to_owned());
    };
    if items.is_empty() {
        return Err("`variants` 에 변형을 하나 이상 준다".to_owned());
    }
    let mut variants = Vec::with_capacity(items.len());
    for (n, item) in items.iter().enumerate() {
        let mut variant =
            Variant::from_value(item.clone()).map_err(|e| format!("`variants[{n}]`: {e}"))?;
        if variant.name.is_none() {
            variant.name = Some(format!("variant-{}", n + 1));
        }
        variants.push(variant);
    }
    let traces = TraceQuery::parse(args.str("traces")?.unwrap_or("")).map_err(|e| e.to_string())?;
    Ok((
        ExperimentRequest {
            kind: ExperimentKind::Compare,
            traces,
            variants,
            from: replay_from(args)?,
        },
        args.bool("confirm_calls")?,
    ))
}

fn propose(args: &Args) -> Result<ProposeRequest, String> {
    args.only(&["patch", "traces", "eval_manifest", "confirm_calls"])?;
    let patch = match args.0.get("patch") {
        Some(value @ Value::Object(_)) => {
            Patch::from_value(value.clone()).map_err(|e| format!("`patch`: {e}"))?
        }
        _ => return Err("`patch` 는 변경안 객체다".to_owned()),
    };
    Ok(ProposeRequest {
        patch,
        traces: args.str("traces")?.unwrap_or("").to_owned(),
        eval_manifest: args.str("eval_manifest")?.map(PathBuf::from),
        confirm_calls: args.bool("confirm_calls")?,
    })
}

/// 도구 인자 객체.
struct Args<'a>(&'a Map<String, Value>);

impl Args<'_> {
    fn only(&self, known: &[&str]) -> Result<(), String> {
        match self.0.keys().find(|k| !known.contains(&k.as_str())) {
            Some(key) => Err(format!(
                "모르는 인자 `{key}`. 받는 인자: {}",
                known.join(", ")
            )),
            None => Ok(()),
        }
    }

    fn str(&self, key: &str) -> Result<Option<&str>, String> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => Err(format!("`{key}` 는 문자열이다")),
        }
    }

    fn required_str(&self, key: &str) -> Result<&str, String> {
        self.str(key)?
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("`{key}` 가 없다"))
    }

    fn bool(&self, key: &str) -> Result<bool, String> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(format!("`{key}` 는 불리언이다")),
        }
    }

    fn u64(&self, key: &str) -> Result<Option<u64>, String> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_u64()
                .map(Some)
                .ok_or_else(|| format!("`{key}` 는 0 이상의 정수다")),
        }
    }

    fn str_list(&self, key: &str) -> Result<Vec<&str>, String> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| {
                    v.as_str()
                        .ok_or_else(|| format!("`{key}` 는 문자열의 배열이다"))
                })
                .collect(),
            Some(_) => Err(format!("`{key}` 는 문자열의 배열이다")),
        }
    }
}
