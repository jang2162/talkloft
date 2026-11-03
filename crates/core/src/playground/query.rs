//! 트레이스 고르기: `traces list` 의 거르기와 `compare --traces <query>` 의 쿼리 (playground.md 「CLI」).

use std::time::Duration;

use serde_json::Value;
use talkloft_store::{
    Correction, ReadOnlyStore, UnixMillis, Utterance, UtteranceFields, UtteranceId,
};

use super::PlaygroundError;

/// `--limit` 이 없을 때(`traces list`, 빈 쿼리).
pub const DEFAULT_TRACE_LIMIT: usize = 20;

/// `traces list` 의 거르기. `limit` 은 거른 뒤에 자른다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceFilter {
    pub since: Option<Duration>,
    pub profile: Option<String>,
    pub tone_changed: bool,
    pub fallback: bool,
    pub corrected: bool,
    pub limit: usize,
}

impl Default for TraceFilter {
    fn default() -> Self {
        Self {
            since: None,
            profile: None,
            tone_changed: false,
            fallback: false,
            corrected: false,
            limit: DEFAULT_TRACE_LIMIT,
        }
    }
}

/// 다시 돌릴 트레이스: ID 목록 또는 거르기.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TraceQuery {
    Ids(Vec<UtteranceId>),
    Filter(TraceFilter),
}

impl TraceQuery {
    /// `compare --traces` 의 문법: 쉼표로 나눈 항목. 항목은 발화 ID(ULID) 또는 `traces list` 의 거르기(`since=1d`,
    /// `profile=<id>`, `limit=N`, `tone-changed`, `fallback`, `corrected`)다. ID 와 거르기를 섞지 않는다. 빈 문자열은
    /// 최근 [`DEFAULT_TRACE_LIMIT`] 개다.
    pub fn parse(text: &str) -> Result<Self, PlaygroundError> {
        let items: Vec<&str> = text
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let bad = |message: String| PlaygroundError::Query(message);
        let mut ids = Vec::new();
        let mut filter = TraceFilter::default();
        let mut filters = 0usize;
        for item in items {
            let (key, value) = match item.split_once('=') {
                Some((k, v)) => (k.trim(), Some(v.trim())),
                None => (item, None),
            };
            match (key, value) {
                (key @ ("since" | "profile" | "limit"), Some("")) => {
                    return Err(bad(format!("`{key}=` 에 값이 없다")));
                }
                ("since", Some(v)) => filter.since = Some(parse_since(v).map_err(bad)?),
                ("profile", Some(v)) => filter.profile = Some(v.to_owned()),
                ("limit", Some(v)) => {
                    filter.limit = v
                        .parse::<usize>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| bad(format!("`limit={v}` 는 1 이상의 정수여야 한다")))?;
                }
                ("tone-changed", None) => filter.tone_changed = true,
                ("fallback", None) => filter.fallback = true,
                ("corrected", None) => filter.corrected = true,
                (_, None) => match item.parse::<UtteranceId>() {
                    Ok(id) => {
                        ids.push(id);
                        continue;
                    }
                    Err(_) => {
                        return Err(bad(format!(
                            "쿼리 항목 `{item}` 을 모른다(발화 ID 또는 since=·profile=·limit=·tone-changed·fallback·corrected)"
                        )));
                    }
                },
                (_, Some(_)) => {
                    return Err(bad(format!(
                        "쿼리 항목 `{item}` 을 모른다(since=·profile=·limit= 만 값을 받는다)"
                    )));
                }
            }
            filters += 1;
        }
        match (ids.is_empty(), filters) {
            (false, 0) => Ok(Self::Ids(ids)),
            (false, _) => Err(bad("쿼리에 발화 ID 와 거르기를 섞을 수 없다".to_owned())),
            (true, _) => Ok(Self::Filter(filter)),
        }
    }
}

/// `30m`, `12h`, `1d`, `2w`. `traces list --since` 와 쿼리의 `since=` 가 같이 쓴다.
pub fn parse_since(s: &str) -> Result<Duration, String> {
    let bad = || format!("`{s}` 는 기간이 아니다. 30m, 12h, 1d, 2w 처럼 쓴다");
    let split = s.find(|c: char| !c.is_ascii_digit()).ok_or_else(bad)?;
    let (n, unit) = s.split_at(split);
    let n: u64 = n.parse().map_err(|_| bad())?;
    let secs = match unit {
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        "w" => 604_800,
        _ => return Err(bad()),
    };
    Ok(Duration::from_secs(n.checked_mul(secs).ok_or_else(bad)?))
}

/// 목록의 한 줄: 발화와 가장 최근 수정.
#[derive(Clone, Debug)]
pub struct TraceRow {
    pub utterance: Utterance,
    pub correction: Option<Correction>,
}

/// 거르기에 맞는 발화를 새것부터 `limit` 개. 톰스톤은 store 가 뺀다.
pub fn select_traces(
    store: &ReadOnlyStore,
    filter: &TraceFilter,
) -> talkloft_store::Result<Vec<TraceRow>> {
    let since = filter.since.map(|d| {
        let ms = i64::try_from(d.as_millis()).unwrap_or(i64::MAX);
        UnixMillis::now().0.saturating_sub(ms)
    });
    // store 에 거르는 쿼리가 없어 여기서 거른다. 목록은 새것부터라 기간 밖이 나오면 멈춘다.
    let mut rows = Vec::new();
    for utterance in store.recent_utterances(u32::MAX)? {
        if rows.len() >= filter.limit {
            break;
        }
        if since.is_some_and(|since| utterance.created_at.0 < since) {
            break;
        }
        let f = &utterance.fields;
        if filter
            .profile
            .as_ref()
            .is_some_and(|p| f.profile_id.as_ref() != Some(p))
        {
            continue;
        }
        if filter.tone_changed && !tone_changed(f) {
            continue;
        }
        if filter.fallback && !fell_back(f) {
            continue;
        }
        let correction = store.latest_correction(&utterance.id)?;
        if filter.corrected && correction.is_none() {
            continue;
        }
        rows.push(TraceRow {
            utterance,
            correction,
        });
    }
    Ok(rows)
}

/// 쿼리를 발화 목록으로 푼다. ID 는 준 순서대로(겹친 것은 한 번), 없거나 지운 ID 는 오류다.
pub(crate) fn resolve(
    store: &ReadOnlyStore,
    query: &TraceQuery,
) -> Result<Vec<Utterance>, PlaygroundError> {
    match query {
        TraceQuery::Filter(filter) => Ok(select_traces(store, filter)?
            .into_iter()
            .map(|row| row.utterance)
            .collect()),
        TraceQuery::Ids(ids) => {
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for id in ids {
                if !seen.insert(*id) {
                    continue;
                }
                let utterance = store
                    .get_utterance(id)?
                    .ok_or_else(|| PlaygroundError::UnknownTrace(id.to_string()))?;
                out.push(utterance);
            }
            Ok(out)
        }
    }
}

/// 말투 등급이 바뀌었거나, 등급은 같아도 종결 어미가 바뀐 문장이 있다(playground.md 「말투 변화 감지」).
pub fn tone_changed(f: &UtteranceFields) -> bool {
    tone_changed_parts(f.tone_shift.as_deref(), f.ending_changes)
}

/// [`tone_changed`] 를 열 값으로. 통계(`stats`)가 같은 판정을 쓴다.
pub(crate) fn tone_changed_parts(tone_shift: Option<&str>, ending_changes: Option<i64>) -> bool {
    tone_shift.is_some() || ending_changes.is_some_and(|n| n > 0)
}

/// LLM 이 폴백으로 끝났거나(`fallback_*`), 체인에서 실패한 시도가 있었거나, STT 시도가 실패했다.
/// 사용자가 취소한 시도(`cancelled`)는 제공자 실패가 아니라 세지 않는다.
pub fn fell_back(f: &UtteranceFields) -> bool {
    fell_back_parts(
        f.llm_skipped_reason.as_deref(),
        f.llm_attempts_json.as_ref().map(|t| t.expose()),
        f.stt_params_json.as_deref(),
    )
}

/// [`fell_back`] 를 열 값으로. 통계(`stats`)가 같은 판정을 쓴다.
pub(crate) fn fell_back_parts(
    llm_skipped_reason: Option<&str>,
    llm_attempts_json: Option<&str>,
    stt_params_json: Option<&str>,
) -> bool {
    let failed = |attempts: Option<&Value>| {
        attempts.and_then(Value::as_array).is_some_and(|a| {
            a.iter()
                .any(|t| t["outcome"] != "ok" && t["outcome"] != "cancelled")
        })
    };
    let llm_attempts = json_column(llm_attempts_json);
    let stt_params = json_column(stt_params_json);
    llm_skipped_reason.is_some_and(|r| r.starts_with("fallback_"))
        || failed(Some(&llm_attempts))
        || failed(stt_params.get("failed_attempts"))
}

/// JSON 열을 값으로. 비었거나 읽지 못하면 `Null`.
pub(crate) fn json_column(text: Option<&str>) -> Value {
    text.and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or(Value::Null)
}
