//! 트레이스 보기의 JSON 모양: `traces list`·`show`·`diff`(playground.md 「CLI」)와 MCP `list_traces`·`get_trace`·
//! `diff_trace`가 같은 값을 낸다. 사람용 출력은 껍데기(CLI)가 이 값을 읽어 만든다.
//!
//! 값에는 받아쓴 내용이 그대로 들어 있다(사용자가 자기 기록을 보려고 부른다). 로그에 싣지 않는다(규칙 3).

use serde_json::{Value, json};
use talkloft_store::{
    Correction, ReadOnlyStore, SensitiveText, UnixMillis, Utterance, UtteranceFields, UtteranceId,
};

use super::{PlaygroundError, TraceRow, fell_back};

/// `traces list --json`: `{"traces": [...]}`.
pub fn trace_list_json(rows: &[TraceRow]) -> Value {
    json!({ "traces": rows.iter().map(list_item).collect::<Vec<_>>() })
}

fn list_item(row: &TraceRow) -> Value {
    let u = &row.utterance;
    let f = &u.fields;
    json!({
        "id": u.id.to_string(),
        "created_at": format_utc(u.created_at),
        "created_at_ms": u.created_at.0,
        "profile_id": f.profile_id,
        "app_id": f.app_id,
        "mode": f.mode.map(|m| m.as_str()),
        "status": f.status.as_str(),
        "stt_provider": f.stt_provider,
        "stt_model": f.stt_model,
        "llm_provider": f.llm_provider,
        "llm_model": f.llm_model,
        "llm_skipped_reason": f.llm_skipped_reason,
        "fallback": fell_back(f),
        "audio_ms": f.audio_ms,
        "latency_ms": f.latency_ms,
        "tone_shift": f.tone_shift,
        "ending_changes": f.ending_changes,
        "corrected": row.correction.is_some(),
        "final_text": expose(&f.final_text),
        "corrected_text": row.correction.as_ref().map(|c| c.corrected_text.expose()),
    })
}

/// 발화 하나와 가장 최근 수정. 없는 발화·톰스톤은 오류다.
pub fn load_trace(
    store: &ReadOnlyStore,
    id: &str,
) -> Result<(Utterance, Option<Correction>), PlaygroundError> {
    let parsed: UtteranceId = id
        .parse()
        .map_err(|e| PlaygroundError::Query(format!("발화 ID `{id}` 가 ULID 가 아니다: {e}")))?;
    let utterance = store
        .get_utterance(&parsed)?
        .ok_or_else(|| PlaygroundError::UnknownTrace(id.to_owned()))?;
    let correction = store.latest_correction(&parsed)?;
    Ok((utterance, correction))
}

/// `traces show <id> [--prompt] --json`: 단계별 상세. `with_prompt` 면 `llm.prompt` 에 트레이스가 가리키는 프롬프트
/// 버전(system 텍스트와 층)을 싣는다 — 원본 요청은 남기지 않으므로 LLM 입력은 `replace.text`, 매개변수는
/// `llm.params` 로 재구성한다.
pub fn trace_detail(
    store: &ReadOnlyStore,
    id: &str,
    with_prompt: bool,
) -> Result<Value, PlaygroundError> {
    let (u, correction) = load_trace(store, id)?;
    let prompt = if with_prompt {
        Some(prompt_json(store, &u.fields)?)
    } else {
        None
    };
    Ok(detail_json(&u, correction.as_ref(), prompt))
}

/// `traces diff <id> --json`: 원문 → 치환 → 최종 → (있으면) 수정의 단어 단위 차이와 말투 변화. 없는 단계는 빠진다.
pub fn trace_diff(store: &ReadOnlyStore, id: &str) -> Result<Value, PlaygroundError> {
    let (u, correction) = load_trace(store, id)?;
    Ok(diff_json(&u, correction.as_ref()))
}

fn detail_json(u: &Utterance, correction: Option<&Correction>, prompt: Option<Value>) -> Value {
    let f = &u.fields;
    let mut llm = json!({
        "provider": f.llm_provider,
        "model": f.llm_model,
        "skipped_reason": f.llm_skipped_reason,
        "ms": f.llm_ms,
        "attempts": json_column(expose(&f.llm_attempts_json)),
        "params": json_column(f.llm_params_json.as_deref()),
        "prompt_version_id": f.prompt_version_id.as_ref().map(|p| p.as_str()),
        "fewshot_ids": json_column(f.fewshot_ids.as_deref()),
        "raw_output": expose(&f.llm_raw_output),
        "guard": json_column(expose(&f.guard_json)),
        "input_tokens": f.llm_input_tokens,
        "output_tokens": f.llm_output_tokens,
    });
    if let Some(prompt) = prompt {
        llm["prompt"] = prompt;
    }
    json!({
        "id": u.id.to_string(),
        "device_id": u.device_id.to_string(),
        "created_at": format_utc(u.created_at),
        "created_at_ms": u.created_at.0,
        "updated_at_ms": u.updated_at.0,
        "status": f.status.as_str(),
        "mode": f.mode.map(|m| m.as_str()),
        "input": {
            "app_id": f.app_id,
            "profile_id": f.profile_id,
            "input_device": f.input_device,
            "audio_ms": f.audio_ms,
            "audio_path": f.audio_path,
        },
        "selection": {
            "text": expose(&f.selected_text),
            "len": f.selected_text_len,
            "hash": f.selected_text_hash,
            "source": f.selection_source.map(|s| s.as_str()),
            "editable": f.selection_editable,
        },
        "stt": {
            "provider": f.stt_provider,
            "model": f.stt_model,
            "language": f.language,
            "params": json_column(f.stt_params_json.as_deref()),
            "chunk_count": f.chunk_count,
            "chunks": json_column(expose(&f.chunks_json)),
            "tail_ms": f.stt_tail_ms,
            "text": expose(&f.raw_text),
        },
        "replace": {
            "hits": json_column(expose(&f.dictionary_hits_json)),
            "text": expose(&f.replaced_text),
        },
        "llm": llm,
        "result": {
            "final_text": expose(&f.final_text),
            "output_mode": f.output_mode.map(|m| m.as_str()),
            "latency_ms": f.latency_ms,
            "preview_ms": f.preview_ms,
            "preview_edit_count": f.preview_edit_count,
            "tone_shift": f.tone_shift,
            "ending_changes": f.ending_changes,
        },
        "correction": correction.map(|c| json!({
            "id": c.id.to_string(),
            "created_at": format_utc(c.created_at),
            "created_at_ms": c.created_at.0,
            "source": c.source.as_str(),
            "corrected_text": c.corrected_text.expose(),
            "edit_ops": json_column(expose(&c.edit_ops_json)),
            "use_as_example": c.use_as_example,
        })),
    })
}

/// 트레이스가 가리키는 프롬프트 버전. 버전이 없거나 행이 없으면 `null`.
fn prompt_json(store: &ReadOnlyStore, f: &UtteranceFields) -> Result<Value, PlaygroundError> {
    let Some(id) = &f.prompt_version_id else {
        return Ok(Value::Null);
    };
    Ok(match store.get_prompt_version(id)? {
        Some(p) => json!({
            "id": p.id.as_str(),
            "base_version": p.base_version,
            "source": p.source.as_str(),
            "created_at": format_utc(p.created_at),
            "system_text": p.system_text.expose(),
            "layers": json_column(Some(p.layers_json.expose())),
        }),
        None => Value::Null,
    })
}

fn diff_json(u: &Utterance, correction: Option<&Correction>) -> Value {
    let f = &u.fields;
    let stages: Vec<(&str, &str)> = [
        ("stt", expose(&f.raw_text)),
        ("replaced", expose(&f.replaced_text)),
        ("final", expose(&f.final_text)),
        ("corrected", correction.map(|c| c.corrected_text.expose())),
    ]
    .into_iter()
    .filter_map(|(stage, text)| Some((stage, text?)))
    .collect();
    let steps: Vec<Value> = stages
        .windows(2)
        .map(|pair| {
            let ((from, a), (to, b)) = (pair[0], pair[1]);
            let ops = word_diff(a, b);
            json!({
                "from": from,
                "to": to,
                "changed": ops.iter().any(|op| op.kind != OpKind::Equal),
                "ops": ops.iter().map(|op| json!({ "op": op.kind.as_str(), "text": op.text })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "id": u.id.to_string(),
        "stages": stages.iter().map(|(stage, text)| json!({ "stage": stage, "text": text })).collect::<Vec<_>>(),
        "steps": steps,
        "tone": { "shift": f.tone_shift, "ending_changes": f.ending_changes },
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpKind {
    Equal,
    Delete,
    Insert,
}

impl OpKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::Delete => "delete",
            Self::Insert => "insert",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Op {
    kind: OpKind,
    text: String,
}

/// 이보다 큰 표는 만들지 않고 통째로 바뀐 것으로 본다. 발화 하나는 수백 단어를 넘지 않는다.
const DIFF_CELL_LIMIT: usize = 4_000_000;

/// 공백으로 나눈 단어 단위 차이(최장 공통 부분열). 바뀐 구간에서는 지운 것이 넣은 것보다 앞에 온다.
fn word_diff(a: &str, b: &str) -> Vec<Op> {
    let a: Vec<&str> = a.split_whitespace().collect();
    let b: Vec<&str> = b.split_whitespace().collect();
    let mut steps: Vec<(OpKind, &str)> = Vec::new();
    if a.len().saturating_mul(b.len()) > DIFF_CELL_LIMIT {
        steps.extend(a.iter().map(|w| (OpKind::Delete, *w)));
        steps.extend(b.iter().map(|w| (OpKind::Insert, *w)));
    } else {
        // lcs[i][j] = a[i..] 와 b[j..] 의 최장 공통 부분열 길이.
        let mut lcs = vec![vec![0u32; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                lcs[i][j] = if a[i] == b[j] {
                    lcs[i + 1][j + 1] + 1
                } else {
                    lcs[i + 1][j].max(lcs[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        let mut pending_inserts = Vec::new();
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                steps.append(&mut pending_inserts);
                steps.push((OpKind::Equal, a[i]));
                i += 1;
                j += 1;
            } else if j < b.len() && (i == a.len() || lcs[i][j + 1] >= lcs[i + 1][j]) {
                pending_inserts.push((OpKind::Insert, b[j]));
                j += 1;
            } else {
                steps.push((OpKind::Delete, a[i]));
                i += 1;
            }
        }
        steps.append(&mut pending_inserts);
    }

    let mut ops: Vec<Op> = Vec::new();
    for (kind, word) in steps {
        match ops.last_mut() {
            Some(last) if last.kind == kind => {
                last.text.push(' ');
                last.text.push_str(word);
            }
            _ => ops.push(Op {
                kind,
                text: word.to_owned(),
            }),
        }
    }
    ops
}

fn expose(text: &Option<SensitiveText>) -> Option<&str> {
    text.as_ref().map(SensitiveText::expose)
}

/// JSON 이 든 TEXT 열을 값으로 푼다. 풀리지 않으면 문자열 그대로 둔다.
fn json_column(text: Option<&str>) -> Value {
    match text {
        None => Value::Null,
        Some(text) => serde_json::from_str(text).unwrap_or_else(|_| Value::from(text)),
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ`.
pub fn format_utc(t: UnixMillis) -> String {
    let secs = t.0.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// 1970-01-01 부터의 일 수 → (년, 월, 일). Howard Hinnant 의 `civil_from_days` 알고리즘.
/// 날짜 하나 때문에 시간 크레이트를 들이지 않으려고 직접 둔다.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ops(a: &str, b: &str) -> Vec<(&'static str, String)> {
        word_diff(a, b)
            .into_iter()
            .map(|op| (op.kind.as_str(), op.text))
            .collect()
    }

    #[test]
    fn word_diff_groups_runs_and_puts_deletes_first() {
        assert_eq!(
            ops("a b c d", "a x y d"),
            [
                ("equal", "a".to_owned()),
                ("delete", "b c".to_owned()),
                ("insert", "x y".to_owned()),
                ("equal", "d".to_owned()),
            ]
        );
        assert_eq!(
            ops("같다 같다", "같다  같다"),
            [("equal", "같다 같다".to_owned())]
        );
        assert_eq!(ops("", "새 말"), [("insert", "새 말".to_owned())]);
        assert_eq!(ops("지운 말", ""), [("delete", "지운 말".to_owned())]);
        assert!(ops("", "").is_empty());
    }

    #[test]
    fn word_diff_keeps_every_word() {
        let (a, b) = ("x a y b z", "a q b r");
        let d = word_diff(a, b);
        let side = |keep: OpKind| {
            d.iter()
                .filter(|op| op.kind == OpKind::Equal || op.kind == keep)
                .map(|op| op.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(side(OpKind::Delete), a);
        assert_eq!(side(OpKind::Insert), b);
    }

    #[test]
    fn utc_format() {
        assert_eq!(format_utc(UnixMillis(0)), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_utc(UnixMillis(1_704_067_200_000 + 3_661_999)),
            "2024-01-01T01:01:01Z"
        );
        assert_eq!(format_utc(UnixMillis(-1)), "1969-12-31T23:59:59Z");
    }
}
