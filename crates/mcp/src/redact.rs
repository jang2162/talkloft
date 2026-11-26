//! `talkloft mcp --redact`: 받아쓴 본문 대신 길이만 보낸다(playground.md 「안전장치」 프라이버시).
//!
//! 허용 목록 방식이다. 결과마다 메타데이터 경로(ID·시각·제공자·모델·상태·사유·말투 변화·시도·매개변수·출력 검사)만
//! 문자열을 그대로 두고, 그 밖의 문자열은 모두 `{"redacted": true, "chars": N, "words": W}` 로 바꾼다. 막을 것만
//! 고르면(거부 목록) 결과에 새 필드가 생길 때 본문이 새어 나간다 — 허용 목록이면 새 필드는 가려지는 쪽으로 틀린다.
//! 수·불리언·`null` 과 객체의 키는 그대로 둔다(키는 결과 모양이 정한 이름이다).
//!
//! 경로는 `traces[].id` 처럼 쓴다: 객체 키는 `.`, 배열 원소는 `[]`. `x.**` 는 `x` 와 그 아래 전부다. 결과 전체를
//! 통과시키는 패턴은 없다 — 쓰기·이력 도구도 경로를 하나씩 적는다.

use serde_json::{Map, Value, json};

/// 설정 미리보기(`settings::preview_json`) 몫마다: 몫 이름·파일·개수·문서 키 경로(예시·스타일·프로필 ID)·프로필 ID.
/// 용어(`vocabulary`)·치환 규칙의 `match`(`replacements`) 목록은 받아쓴 말을 드러내 가리고 개수(`counts`)만 남긴다
/// (`get_prompt` 가 용어를 가리는 것과 같다).
macro_rules! settings_preview {
    ($at:literal) => {
        [
            concat!($at, "[].part"),
            concat!($at, "[].file"),
            concat!($at, "[].counts.**"),
            concat!($at, "[].keys.**"),
            concat!($at, "[].profiles.**"),
        ]
    };
}

/// 변경 기록(`settings::change_json`) 하나.
macro_rules! change {
    ($at:literal) => {
        [
            concat!($at, ".id"),
            concat!($at, ".created_at_ms"),
            concat!($at, ".created_at"),
            concat!($at, ".source"),
            concat!($at, ".kinds.**"),
        ]
    };
}

/// 문자열을 가린 값. 단어 차이(`diff_trace` 의 `ops`)는 연산 종류와 이 수가 순서대로 남아 차이 위치가 된다.
pub fn redacted(text: &str) -> Value {
    json!({
        "redacted": true,
        "chars": text.chars().count(),
        "words": text.split_whitespace().count(),
    })
}

/// `allowed` 경로 밖의 문자열을 모두 가린다.
pub fn redact(value: &Value, allowed: &[&str]) -> Value {
    walk(value, String::new(), allowed)
}

fn walk(value: &Value, path: String, allowed: &[&str]) -> Value {
    match value {
        Value::String(text) => {
            if is_allowed(&path, allowed) {
                value.clone()
            } else {
                redacted(text)
            }
        }
        Value::Array(items) => {
            let path = format!("{path}[]");
            Value::Array(
                items
                    .iter()
                    .map(|item| walk(item, path.clone(), allowed))
                    .collect(),
            )
        }
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (key, item) in map {
                let child = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                out.insert(key.clone(), walk(item, child, allowed));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn is_allowed(path: &str, allowed: &[&str]) -> bool {
    allowed
        .iter()
        .any(|pattern| match pattern.strip_suffix(".**") {
            Some(prefix) => {
                path == prefix
                    || path
                        .strip_prefix(prefix)
                        .is_some_and(|rest| rest.starts_with('.') || rest.starts_with("[]"))
            }
            None => path == *pattern,
        })
}

/// `list_traces`(`traces list --json`).
pub const LIST_TRACES: &[&str] = &[
    "traces[].id",
    "traces[].created_at",
    "traces[].profile_id",
    "traces[].app_id",
    "traces[].mode",
    "traces[].status",
    "traces[].stt_provider",
    "traces[].stt_model",
    "traces[].llm_provider",
    "traces[].llm_model",
    "traces[].llm_skipped_reason",
    "traces[].tone_shift",
];

/// `get_trace`(`traces show --json`)와 리소스 `talkloft://trace/{id}`. 선택 텍스트·STT 조각 텍스트와 문맥
/// 프롬프트·치환 적중(`hits[]` 의 `from`·`match`·`to` — 위치 `start`·`end` 와 함께면 「이 발화의 n번째 글자에 무엇이라고
/// 말했다」가 된다)·LLM 원본 응답·프롬프트 본문(사용자 예시가 들어 있다)·수정 텍스트와 편집 연산은 가린다.
/// 치환 규칙 문자열은 `get_prompt` 가 용어를 가리는 것과 같은 쪽이다.
pub const GET_TRACE: &[&str] = &[
    "id",
    "device_id",
    "created_at",
    "status",
    "mode",
    "input.**",
    "selection.len",
    "selection.hash",
    "selection.source",
    "selection.editable",
    "stt.provider",
    "stt.model",
    "stt.language",
    "stt.params.**",
    "stt.chunks[].provider",
    "stt.chunks[].model",
    "llm.provider",
    "llm.model",
    "llm.skipped_reason",
    "llm.attempts.**",
    "llm.params.**",
    "llm.prompt_version_id",
    "llm.fewshot_ids.**",
    "llm.guard.**",
    "llm.prompt.id",
    "llm.prompt.base_version",
    "llm.prompt.source",
    "llm.prompt.created_at",
    "result.output_mode",
    "result.tone_shift",
    "correction.id",
    "correction.created_at",
    "correction.source",
];

/// `diff_trace`(`traces diff --json`). 단계 이름·연산 종류·말투 변화만 남는다.
pub const DIFF_TRACE: &[&str] = &[
    "id",
    "stages[].stage",
    "steps[].from",
    "steps[].to",
    "steps[].ops[].op",
    "tone.shift",
];

/// `get_prompt`(`prompt show --json`)와 리소스 `talkloft://prompt/effective…`. 층의 이름·출처만 남고 system 본문과
/// 층 내용(규칙·지침·용어·예시)은 가린다.
pub const GET_PROMPT: &[&str] = &[
    "profile.id",
    "profile.source",
    "version_id",
    "base_version",
    "style.name",
    "style.base",
    "layers[].layer",
    "layers[].origin",
    "layers[].version",
    "layers[].name",
    "layers[].profile",
];

/// 다시 돌린 결과 한 줄(`results[]`)의 메타데이터. 입력·원래 최종·다시 돌린 텍스트·원본 응답은 가린다. `--from stt` 의
/// 다시 받아쓴 결과(`stt`)는 상태·제공자·모델·언어와 조각의 제공자·모델만 남기고 받아쓴 글(`text`·조각 `text`)과 원래 STT 원문
/// (`original.raw_text`)은 가린다. 조각 수·용어 수 같은 수는 원래 남는다.
const RESULTS: [&str; 25] = [
    "results[].trace_id",
    // 맥락 방식 발화를 어떻게 재현했나(`selected_text`·`not_stored`). 선택 텍스트 본문은 싣지 않는다.
    "results[].context",
    "results[].eval_item",
    "results[].variant",
    "results[].profile_id",
    "results[].original.llm_provider",
    "results[].original.llm_model",
    "results[].original.llm_skipped_reason",
    "results[].original.prompt_version_id",
    "results[].original.tone_shift",
    "results[].replay.outcome",
    "results[].replay.provider",
    "results[].replay.model",
    "results[].replay.reason",
    "results[].replay.prompt_version_id",
    "results[].replay.attempts.**",
    "results[].replay.params.**",
    "results[].replay.guard.**",
    "results[].replay.tone_shift",
    "results[].stt.status",
    "results[].stt.provider",
    "results[].stt.model",
    "results[].stt.language",
    "results[].stt.chunks[].provider",
    "results[].stt.chunks[].model",
];

/// `replay`·`compare_variants`(`replay`·`compare --json`). 변형의 지침·지시문 본문은 가린다.
pub fn experiment() -> Vec<&'static str> {
    let mut paths = vec![
        "run.**",
        "variants[].name",
        "variants[].llm.**",
        "variants[].model",
        "variants[].style",
        "traces.**",
        "eval_items.**",
        "summary.**",
    ];
    paths.extend(RESULTS);
    paths
}

/// `propose_prompt_change`(`prompt propose --json`). 건너뛴 것(`notes`)·설정 경고는 규칙 줄이나 예시를 인용할 수
/// 있어 가린다.
pub fn proposal() -> Vec<&'static str> {
    let mut paths = vec![
        "run.**",
        "parts.**",
        "eval_set.used",
        "eval_set.source",
        "eval_set.reason",
        "metrics.**",
        "warnings[].code",
        "warnings[].message",
        "run_warnings.**",
        "proposal.**",
    ];
    paths.extend(settings_preview!("settings_preview"));
    paths.extend(RESULTS);
    paths
}

/// 설정 진단(`settings::diagnostics_json`): 심각도·파일·위치·키 경로. `message` 는 값을 인용할 수 있어 가린다.
const DIAGNOSTICS: [&str; 5] = [
    "warnings[].severity",
    "warnings[].file",
    "warnings[].line",
    "warnings[].column",
    "warnings[].path",
];

/// `apply_prompt_change`(`prompt apply --json`).
pub fn apply() -> Vec<&'static str> {
    let mut paths = vec!["proposal", "status", "prompt_versions.**"];
    paths.extend(change!("change"));
    paths.extend(DIAGNOSTICS);
    paths
}

/// `rollback_prompt`(`prompt rollback --json`). 되돌릴 변경은 이전 세션·다른 에이전트가 적용했을 수 있어, 미리보기의
/// 용어·치환 규칙을 `propose_prompt_change` 와 같이 가린다.
pub fn rollback() -> Vec<&'static str> {
    let mut paths = vec!["rolled_back", "written", "prompt_versions.**"];
    paths.extend(change!("change"));
    paths.extend(settings_preview!("preview"));
    paths.extend(DIAGNOSTICS);
    paths
}

/// `list_prompt_history`(`prompt history --json`): 변경 기록·버전의 ID·시각·출처·몫 이름.
pub fn history() -> Vec<&'static str> {
    let mut paths = vec![
        "changes[].proposal",
        "changes[].prompt_versions.**",
        "changes[].rollback",
        "versions[].id",
        "versions[].created_at_ms",
        "versions[].source",
        "versions[].base_version",
        "versions[].change_id",
    ];
    paths.extend(change!("changes[]"));
    paths
}

/// `get_stats`(`stats --json`). 수치는 그대로 남고, 문자열은 기간·시간대·필터·앱 ID·프로필 ID·제공자·모델·상태·사유·통화·
/// 날짜·식만 남는다(`list_traces` 가 앱·프로필·제공자를 남기는 것과 같은 쪽). 치환 규칙의 `match`(많이 쓰인 규칙·안 쓰인
/// 규칙)는 받아쓴 말을 드러내 가린다(`get_trace` 의 치환 적중, `get_prompt` 의 용어와 같다).
pub const GET_STATS: &[&str] = &[
    "period.**",
    "filters.**",
    "settings.**",
    "summary.**",
    "previous.**",
    "saved.**",
    "pattern.profiles[].key",
    "pattern.apps[].key",
    "quality.**",
    "speed.**",
    "stability.**",
    "cost.**",
    "daily[].date",
    "daily[].by_profile[].profile_id",
    "by_app_profile[].app_id",
    "by_app_profile[].profile_id",
    "groups.by",
    "groups.rows[].key",
    "groups.rows[].cost[].currency",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_outside_the_allowlist_become_lengths() {
        let value = json!({
            "id": "01J",
            "text": "비밀 내용",
            "n": 3,
            "ok": true,
            "none": null,
            "items": [{ "id": "a", "body": "x y" }],
            "meta": { "deep": { "s": "keep" } },
        });
        let out = redact(&value, &["id", "items[].id", "meta.**"]);
        assert_eq!(
            out,
            json!({
                "id": "01J",
                "text": { "redacted": true, "chars": 5, "words": 2 },
                "n": 3,
                "ok": true,
                "none": null,
                "items": [{ "id": "a", "body": { "redacted": true, "chars": 3, "words": 2 } }],
                "meta": { "deep": { "s": "keep" } },
            })
        );
    }

    #[test]
    fn prefix_patterns_stop_at_segment_boundaries() {
        assert!(is_allowed("llm.params", &["llm.params.**"]));
        assert!(is_allowed("llm.params[].x", &["llm.params.**"]));
        assert!(is_allowed("llm.params.temperature", &["llm.params.**"]));
        assert!(!is_allowed("llm.params_text", &["llm.params.**"]));
        assert!(!is_allowed("llm.provider2", &["llm.provider"]));
        // 전체를 통과시키는 패턴은 없다.
        assert!(!is_allowed("anything", &["**"]));
    }

    /// `--from stt` 결과(`SttRerun::to_json`)의 메타데이터(상태·제공자·모델·언어, 조각의 제공자·모델)는 남고, 받아쓴 글과 원래 STT 원문은 가려진다.
    #[test]
    fn rerun_stt_keeps_metadata_and_hides_transcripts() {
        let value = json!({ "results": [{
            "trace_id": "01J",
            "original": { "raw_text": "원래 받아쓴 말" },
            "stt": {
                "text": "다시 받아쓴 말",
                "status": "complete",
                "provider": "local",
                "model": "whisper-large-v3-turbo",
                "language": "ko",
                "chunks": [{ "text": "다시 받아쓴", "provider": "local", "model": "m1", "start_ms": 0 }],
                "vocabulary_len": 3,
            },
        }]});
        for allowed in [experiment(), proposal()] {
            let out = redact(&value, &allowed);
            let stt = &out["results"][0]["stt"];
            assert_eq!(stt["status"], "complete");
            assert_eq!(stt["provider"], "local");
            assert_eq!(stt["model"], "whisper-large-v3-turbo");
            assert_eq!(stt["language"], "ko");
            assert_eq!(stt["vocabulary_len"], 3);
            assert_eq!(stt["chunks"][0]["start_ms"], 0);
            assert_eq!(stt["chunks"][0]["provider"], "local");
            assert_eq!(stt["chunks"][0]["model"], "m1");
            assert_eq!(stt["text"]["redacted"], true);
            assert_eq!(stt["chunks"][0]["text"]["redacted"], true);
            assert_eq!(out["results"][0]["original"]["raw_text"]["redacted"], true);
        }
    }

    #[test]
    fn unknown_fields_are_hidden_by_default() {
        // 결과에 새 필드가 생겨도 허용 목록에 넣기 전까지는 가려진다.
        let value = json!({ "traces": [{ "id": "a", "new_text_field": "받아쓴 말" }] });
        let out = redact(&value, LIST_TRACES);
        assert_eq!(out["traces"][0]["id"], "a");
        assert_eq!(out["traces"][0]["new_text_field"]["redacted"], true);
    }
}
