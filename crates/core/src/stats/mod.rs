//! 사용 통계(D-18, stats-dashboard.md). `talkloft stats`·MCP `get_stats`·앱 「통계」 탭이 같은 [`StatsReport`] 를 받는다.
//!
//! - [`Period`]·[`Range`]·[`parse_period`]: 기간을 UTC 경계로. 날짜 칸은 넘겨받은 시간대의 로컬 날짜다.
//! - [`report`]: 기록 DB 에서 행을 읽어([`StatsRow`], 텍스트 없음) [`compute`] 로 계산한다.
//! - [`compute`]: 순수 계산 — 합계, 백분위(최근접 순위), 절약 시간 식, 날짜·요일×시간 칸, 단가 × 토큰.
//!
//! 「입력 성공」은 `status` 가 `inserted`·`insert_unconfirmed`·`clipboard_only` 인 발화다(결과 텍스트를 사용자가
//! 받았다). 앱이 넣지 못했다고 알린 `insert_failed` 는 들지 않는다(D-78). 사용량·절약·패턴·품질·속도·사전은 그
//! 발화로, 안정성·비용은 톰스톤이 아닌 모든 발화로 센다.
//!
//! 다른 기기에서 받은 발화(기록 동기화, D-71 작업 D)는 재는 값이 비어 있다. 재는 값으로 내는 지표(절약한 시간, 미리보기에서
//! 고친 비율)는 그 발화를 건너뛰고 건너뛴 수를 함께 싣는다(D-82, [`measured`]). 횟수·글자 수·패턴·수정 비율·상태별 건수에는
//! 그대로 든다.

mod period;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Serialize;
use serde_json::Value;
use talkloft_config::ConfigSet;
pub use talkloft_config::config_file::Price;
use talkloft_store::{
    DictionaryHitRow, OutputMode, ReadOnlyStore, SensitiveText, StatsQuery, StatsRow, UnixMillis,
    UtteranceStatus,
};

use crate::playground::{fell_back_parts, json_column, tone_changed_parts};

pub use period::{Period, Range, local_date, parse_period, start_of};
use period::{local_rfc3339, timestamp, zone_name};

/// 속도 추이의 목표선(stats-dashboard.md 「화면」).
pub const TARGET_LATENCY_MS: i64 = 2_000;
/// 사전 표의 「많이 쓰인 규칙」 개수.
pub const TOP_RULES: usize = 10;
/// 절약한 시간 식(화면·CLI 가 함께 보인다).
pub const SAVED_FORMULA: &str =
    "글자 수 × 60000 ÷ typing_cpm − (말한 시간 + 처리 대기 + 미리보기 편집 시간)";

/// `--by`·`group_by`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupBy {
    Day,
    Profile,
    App,
    Provider,
}

impl GroupBy {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "day" => Ok(Self::Day),
            "profile" => Ok(Self::Profile),
            "app" => Ok(Self::App),
            "provider" => Ok(Self::Provider),
            other => Err(format!(
                "`{other}`로는 묶을 수 없습니다. day, profile, app, provider 중 하나입니다"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Profile => "profile",
            Self::App => "app",
            Self::Provider => "provider",
        }
    }
}

/// 무엇을 셀지.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatsRequest {
    pub period: Period,
    /// 「지난 기간 대비」를 셀 앞 구간. 없으면 증감을 내지 않는다. 화면 범위는 [`Range::previous`], CLI·MCP 의 기간
    /// 문법은 [`Period::previous`](같은 길이)로 정한다.
    pub previous: Option<Period>,
    pub profile: Option<String>,
    pub app: Option<String>,
    pub group_by: Option<GroupBy>,
}

/// 계산에 쓰는 설정: 타이핑 속도, 단가, 지금 있는 치환 규칙(「안 쓰인 규칙」용).
#[derive(Clone, Debug, PartialEq)]
pub struct StatsSettings {
    pub typing_cpm: u32,
    pub prices: BTreeMap<String, Price>,
    pub replacements: Vec<String>,
}

impl StatsSettings {
    pub fn from_config(set: &ConfigSet) -> Self {
        Self {
            typing_cpm: set.config.stats.typing_cpm,
            prices: set.config.stats.prices.clone(),
            replacements: set
                .dictionary
                .replacements
                .iter()
                .map(|r| r.pattern.clone())
                .collect(),
        }
    }
}

/// 기록 DB 에서 읽어 계산한다. 앞 기간이 있으면 그 행도 읽는다.
pub fn report(
    store: &ReadOnlyStore,
    request: &StatsRequest,
    settings: &StatsSettings,
    tz: &TimeZone,
) -> talkloft_store::Result<StatsReport> {
    report_with(|query| store.stats_rows(query), request, settings, tz)
}

/// [`report`] 의 행 읽기를 바꿔 끼울 수 있는 꼴. 앱은 읽기 쓰기로 연 기록 DB(`Store`)로 부른다.
pub fn report_with<E>(
    mut load: impl FnMut(&StatsQuery) -> Result<Vec<StatsRow>, E>,
    request: &StatsRequest,
    settings: &StatsSettings,
    tz: &TimeZone,
) -> Result<StatsReport, E> {
    let query = |period: Period| StatsQuery {
        since: period.since,
        until: Some(period.until),
        profile: request.profile.clone(),
        app: request.app.clone(),
    };
    let rows = load(&query(request.period))?;
    let previous = match request.previous {
        Some(period) => Some((period, load(&query(period))?)),
        None => None,
    };
    Ok(compute(
        &rows,
        previous.as_ref().map(|(p, r)| (*p, r.as_slice())),
        request,
        settings,
        tz,
    ))
}

// --- 결과 ------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StatsReport {
    pub period: PeriodView,
    pub filters: Filters,
    pub settings: SettingsView,
    pub summary: Summary,
    /// 같은 길이의 바로 앞 구간. 전체 기간이면 `null`.
    pub previous: Option<PreviousView>,
    pub saved: Saved,
    pub pattern: Pattern,
    pub quality: Quality,
    pub speed: Speed,
    pub stability: Stability,
    pub cost: Cost,
    pub dictionary: DictionaryView,
    pub daily: Vec<Day>,
    pub by_app_profile: Vec<AppProfileRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<Groups>,
}

impl StatsReport {
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PeriodView {
    pub since_ms: Option<i64>,
    pub until_ms: i64,
    /// 로컬 시각(RFC 3339).
    pub since: Option<String>,
    pub until: String,
    /// 날짜·요일×시간 칸을 나눈 시간대.
    pub timezone: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Filters {
    pub profile: Option<String>,
    pub app: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SettingsView {
    pub typing_cpm: u32,
    /// 단가가 있는 제공자 ID.
    pub priced_providers: Vec<String>,
}

/// 요약 숫자(화면 맨 위).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    /// 입력 성공 발화 수.
    pub dictations: u64,
    pub chars: i64,
    pub words: i64,
    /// 말한 시간(`audio_ms` 합).
    pub spoken_ms: i64,
    pub saved_ms: i64,
    /// 통화별 예상 비용. 단가가 없는 제공자는 빠진다.
    pub cost: Vec<Money>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PreviousView {
    pub since_ms: i64,
    pub until_ms: i64,
    pub summary: Summary,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Money {
    pub currency: Option<String>,
    pub amount: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Saved {
    pub saved_ms: i64,
    /// 타이핑했다면 걸렸을 시간.
    pub typing_ms: i64,
    pub spoken_ms: i64,
    /// 키를 뗀 뒤 입력(미리보기면 미리보기가 뜰 때)까지(`latency_ms` 합).
    pub wait_ms: i64,
    /// 미리보기를 연 뒤 입력·취소까지(`preview_ms` 합).
    pub preview_ms: i64,
    pub typing_cpm: u32,
    pub formula: &'static str,
    /// 재는 값이 없어 이 식에서 뺀 입력 성공 발화(다른 기기에서 받은 기록, D-82). `typing_ms` 도 이 발화의 글자를 세지 않는다.
    pub unmeasured: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pattern {
    /// 요일(1=월 … 7=일)×시간(0–23) 칸 중 받아쓰기가 있는 것.
    pub heatmap: Vec<HeatCell>,
    pub profiles: Vec<Share>,
    pub apps: Vec<Share>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HeatCell {
    pub weekday: i8,
    pub hour: i8,
    pub dictations: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Share {
    pub key: Option<String>,
    pub dictations: u64,
    pub chars: i64,
    /// 받아쓰기 횟수 비율.
    pub share: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Quality {
    pub dictations: u64,
    /// 사용자가 기록 화면·`fix_last` 로 고친 발화.
    pub corrected: u64,
    pub correction_rate: Option<f64>,
    /// 미리보기로 간 발화와 그중 조각을 바꾼 것.
    pub preview: u64,
    pub preview_edited: u64,
    pub preview_edit_rate: Option<f64>,
    /// 미리보기로 갔지만 재는 값이 없어 `preview` 에서 뺀 발화(다른 기기에서 받은 기록, D-82).
    pub preview_unmeasured: u64,
    /// 말투 판정이 있는 발화와 그중 말투가 바뀐 것.
    pub tone_checked: u64,
    pub tone_changed: u64,
    pub tone_change_rate: Option<f64>,
    /// 출력 검사 보고서가 있는 발화와 그중 검사에 실패한 응답이 있는 것.
    pub guard_checked: u64,
    pub guard_failed: u64,
    pub guard_fail_rate: Option<f64>,
    /// 프로필별 말투 변화(화면이 플레이그라운드 안내를 고른다). 받아쓰기가 많은 순.
    pub profiles: Vec<ProfileTone>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProfileTone {
    pub profile_id: Option<String>,
    pub dictations: u64,
    pub tone_checked: u64,
    pub tone_changed: u64,
    pub tone_change_rate: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Speed {
    pub target_ms: i64,
    pub latency_ms: Spread,
    pub stt_tail_ms: Spread,
    /// LLM 요청을 실제로 보낸 입력 성공 발화의 `llm_ms`(체인이 비었거나 한 칸도 부르지 못한 발화는 뺀다).
    pub llm_ms: Spread,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Spread {
    pub n: u64,
    pub p50: Option<i64>,
    pub p90: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stability {
    /// 톰스톤이 아닌 모든 발화.
    pub utterances: u64,
    pub statuses: Vec<Count>,
    /// LLM 을 부른 발화(`llm_provider` 가 있거나 사유가 `fallback_*`).
    pub llm_called: u64,
    /// `llm_skipped_reason` 이 `fallback_*`.
    pub fallback: u64,
    pub fallback_rate: Option<f64>,
    /// `llm_skipped_reason` 별 건수(`short_utterance`·`disabled` 포함).
    pub reasons: Vec<Count>,
    /// `traces list --fallback` 과 같은 판정(체인 안 실패·STT 실패 포함).
    pub provider_failures: u64,
    /// 붙여넣기 영수증을 못 받은 발화(`insert_unconfirmed`).
    pub insert_unconfirmed: u64,
    /// 앱이 입력 칸에 넣지 못했다고 알린 발화(`insert_failed`, Android, D-78).
    pub insert_failed: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Count {
    pub key: String,
    pub count: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Cost {
    pub providers: Vec<ProviderCost>,
    pub total: Vec<Money>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProviderCost {
    pub provider: String,
    pub model: Option<String>,
    pub utterances: u64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    /// 토큰이 기록되지 않은 발화 수(제공자가 알리지 않음).
    pub missing_tokens: u64,
    pub price: Option<Price>,
    /// 단가가 없으면 `null` — 토큰만 보인다.
    pub cost: Option<f64>,
    pub currency: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DictionaryView {
    /// 지금 설정의 치환 규칙 수.
    pub rules: usize,
    pub top: Vec<RuleHits>,
    /// 지금 있는 규칙 중 기간 안에 한 번도 맞지 않은 것.
    pub unused: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RuleHits {
    #[serde(rename = "match")]
    pub pattern: String,
    pub hits: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Day {
    /// 로컬 날짜(`YYYY-MM-DD`).
    pub date: String,
    pub dictations: u64,
    pub chars: i64,
    pub by_profile: Vec<ProfileChars>,
    pub latency_p50_ms: Option<i64>,
    pub latency_p90_ms: Option<i64>,
    pub correction_rate: Option<f64>,
    pub tone_change_rate: Option<f64>,
    pub fallback_rate: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProfileChars {
    pub profile_id: Option<String>,
    pub chars: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppProfileRow {
    pub app_id: Option<String>,
    pub profile_id: Option<String>,
    pub dictations: u64,
    pub chars: i64,
    pub corrected: u64,
    pub correction_rate: Option<f64>,
    pub latency_avg_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Groups {
    pub by: &'static str,
    pub rows: Vec<Group>,
}

/// `--by` 로 묶은 한 칸. 사용량·수정·지연은 입력 성공 발화, 토큰·비용은 모든 발화다.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Group {
    pub key: Option<String>,
    pub dictations: u64,
    pub chars: i64,
    pub words: i64,
    pub spoken_ms: i64,
    pub saved_ms: i64,
    pub corrected: u64,
    pub correction_rate: Option<f64>,
    pub latency_p50_ms: Option<i64>,
    pub latency_p90_ms: Option<i64>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost: Vec<Money>,
}

// --- 계산 ------------------------------------------------------------------------------------

/// 입력 성공: 사용자가 결과 텍스트를 받았다. `insert_failed`(넣지 못했다고 알림, D-78)는 아니다.
pub fn delivered(status: UtteranceStatus) -> bool {
    matches!(
        status,
        UtteranceStatus::Inserted
            | UtteranceStatus::InsertUnconfirmed
            | UtteranceStatus::ClipboardOnly
    )
}

/// 최근접 순위 백분위: 오름차순 정렬 뒤 `ceil(q × n)` 번째. 비었으면 `None`.
pub fn percentile(sorted: &[i64], q: f64) -> Option<i64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (q * sorted.len() as f64).ceil() as usize;
    Some(sorted[rank.clamp(1, sorted.len()) - 1])
}

/// 타이핑했다면 걸렸을 시간(ms). 반올림.
pub fn typing_ms(chars: i64, typing_cpm: u32) -> i64 {
    if typing_cpm == 0 {
        return 0;
    }
    ((chars as f64) * 60_000.0 / f64::from(typing_cpm)).round() as i64
}

/// 토큰 × 단가.
pub fn token_cost(input_tokens: i64, output_tokens: i64, price: &Price) -> f64 {
    input_tokens as f64 / 1e6 * price.input_per_mtok
        + output_tokens as f64 / 1e6 * price.output_per_mtok
}

/// 이 기기가 재는 값을 기록한 발화인가(D-82). 이 기기의 기록은 `trace.rs` 의 한 길(`Trace::to_new_utterance`)로만 쓰이고 그 길은 상태와 상관없이
/// `audio_ms` 를 늘 채운다. 다른 기기에서 받은 발화는 동기화하는 열(결과 글·상태·앱·프로필·`mode`·`output_mode`·시각)만
/// 있어 `audio_ms` 가 비었다. 미리보기(D-19) 이전 기록의 빈 미리보기 열이나 이 기기의 실패 발화는 여기서 갈리지 않는다.
pub fn measured(r: &StatsRow) -> bool {
    r.audio_ms.is_some()
}

fn rate(part: u64, whole: u64) -> Option<f64> {
    (whole > 0).then(|| part as f64 / whole as f64)
}

fn llm_called(r: &StatsRow) -> bool {
    r.llm_provider.is_some() || is_fallback(r)
}

/// LLM 요청을 실제로 보낸 발화: 결과를 낸 제공자가 있거나, `llm_params_json`(요청을 만든 제공자마다 실은 매개변수)이
/// 빈 배열이 아니다. 체인이 비었거나(`fallback_no_provider`), 예산이 끝나 건너뛰었거나, 키가 없어 요청을 만들지 않은
/// 칸(`auth` 시도, `elapsed_ms` 0)뿐인 발화도 `llm_ms` 를 0 근처로 남기므로, LLM 시간 백분위에는 이것만 넣는다.
/// [`llm_called`] 보다 좁다.
fn llm_sent(r: &StatsRow) -> bool {
    r.llm_provider.is_some()
        || json_column(r.llm_params_json.as_deref())
            .as_array()
            .is_some_and(|a| !a.is_empty())
}

fn is_fallback(r: &StatsRow) -> bool {
    r.llm_skipped_reason
        .as_deref()
        .is_some_and(|reason| reason.starts_with("fallback_"))
}

fn tone_checked(r: &StatsRow) -> bool {
    r.ending_changes.is_some() || r.tone_shift.is_some()
}

fn tone_changed(r: &StatsRow) -> bool {
    tone_changed_parts(r.tone_shift.as_deref(), r.ending_changes)
}

/// 출력 검사 보고서: (있다, 실패한 응답이 있다).
fn guard(r: &StatsRow) -> (bool, bool) {
    let value = json_column(r.guard_json.as_ref().map(|t| t.expose()));
    match value.as_array() {
        Some(reports) if !reports.is_empty() => {
            (true, reports.iter().any(|report| report["passed"] == false))
        }
        _ => (false, false),
    }
}

fn provider_failure(r: &StatsRow) -> bool {
    fell_back_parts(
        r.llm_skipped_reason.as_deref(),
        r.llm_attempts_json.as_ref().map(|t| t.expose()),
        r.stt_params_json.as_deref(),
    )
}

/// 한 발화의 `dictionary_hits_json` 에서 맞은 규칙의 `match`. 같은 규칙이 두 번 맞았으면 두 번 나온다.
fn hits(json: Option<&SensitiveText>) -> Vec<String> {
    let value = json_column(json.map(|t| t.expose()));
    value
        .as_array()
        .map(|hits| {
            hits.iter()
                .filter_map(|h| h["match"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// 규칙(`match`)마다 맞은 횟수. 통계의 사전 지표와 사전 화면의 규칙별 횟수가 같은 셈을 쓴다.
fn tally_hits<'a>(jsons: impl Iterator<Item = Option<&'a SensitiveText>>) -> HashMap<String, u64> {
    let mut tally: HashMap<String, u64> = HashMap::new();
    for json in jsons {
        for pattern in hits(json) {
            *tally.entry(pattern).or_default() += 1;
        }
    }
    tally
}

/// 사전 화면의 규칙별 적용 횟수(config.md 「1단계 설정 화면」의 사전 화면). `replacements` 순서 그대로 규칙마다 하나씩,
/// 맞은 적이 없으면 0 이다. 입력 성공 발화만 센다 — 통계 보고서의 사전 지표(`dictionary`)와 같은 판정이다.
pub fn rule_hits(rows: &[DictionaryHitRow], replacements: &[String]) -> Vec<RuleHits> {
    let tally = tally_hits(
        rows.iter()
            .filter(|r| delivered(r.status))
            .map(|r| Some(&r.dictionary_hits_json)),
    );
    replacements
        .iter()
        .map(|pattern| RuleHits {
            pattern: pattern.clone(),
            hits: tally.get(pattern).copied().unwrap_or(0),
        })
        .collect()
}

/// 입력 성공 발화의 합계.
#[derive(Default)]
struct Usage {
    dictations: u64,
    chars: i64,
    words: i64,
    /// 재는 값이 있는 발화의 글자 — 절약한 시간의 타이핑 추정은 이것만 센다(D-82).
    measured_chars: i64,
    /// 재는 값이 없는 발화 수(D-82).
    unmeasured: u64,
    spoken_ms: i64,
    wait_ms: i64,
    preview_ms: i64,
    corrected: u64,
    latencies: Vec<i64>,
}

impl Usage {
    fn add(&mut self, r: &StatsRow) {
        self.dictations += 1;
        self.chars += r.final_chars;
        self.words += r.final_words;
        if measured(r) {
            self.measured_chars += r.final_chars;
        } else {
            self.unmeasured += 1;
        }
        self.spoken_ms += r.audio_ms.unwrap_or(0);
        self.wait_ms += r.latency_ms.unwrap_or(0);
        self.preview_ms += r.preview_ms.unwrap_or(0);
        self.corrected += u64::from(r.user_corrected);
        if let Some(ms) = r.latency_ms {
            self.latencies.push(ms);
        }
    }

    fn saved_ms(&self, typing_cpm: u32) -> i64 {
        typing_ms(self.measured_chars, typing_cpm)
            - (self.spoken_ms + self.wait_ms + self.preview_ms)
    }

    fn spread(&mut self) -> (Option<i64>, Option<i64>) {
        self.latencies.sort_unstable();
        (
            percentile(&self.latencies, 0.5),
            percentile(&self.latencies, 0.9),
        )
    }
}

/// 제공자·모델별 토큰.
#[derive(Default)]
struct Tokens {
    utterances: u64,
    input: i64,
    output: i64,
    missing: u64,
}

impl Tokens {
    fn add(&mut self, r: &StatsRow) {
        self.utterances += 1;
        self.input += r.llm_input_tokens.unwrap_or(0);
        self.output += r.llm_output_tokens.unwrap_or(0);
        if r.llm_input_tokens.is_none() && r.llm_output_tokens.is_none() {
            self.missing += 1;
        }
    }
}

/// 제공자별 토큰에 단가를 매기고 통화별로 더한다.
fn priced(by_provider: &BTreeMap<String, Tokens>, prices: &BTreeMap<String, Price>) -> Vec<Money> {
    let mut totals: BTreeMap<Option<String>, f64> = BTreeMap::new();
    for (provider, tokens) in by_provider {
        if let Some(price) = prices.get(provider) {
            *totals.entry(price.currency.clone()).or_default() +=
                token_cost(tokens.input, tokens.output, price);
        }
    }
    totals
        .into_iter()
        .map(|(currency, amount)| Money { currency, amount })
        .collect()
}

fn provider_tokens<'a>(rows: impl Iterator<Item = &'a StatsRow>) -> BTreeMap<String, Tokens> {
    let mut out: BTreeMap<String, Tokens> = BTreeMap::new();
    for r in rows {
        if let Some(provider) = &r.llm_provider {
            out.entry(provider.clone()).or_default().add(r);
        }
    }
    out
}

fn summary(rows: &[StatsRow], settings: &StatsSettings) -> Summary {
    let mut usage = Usage::default();
    for r in rows.iter().filter(|r| delivered(r.status)) {
        usage.add(r);
    }
    Summary {
        dictations: usage.dictations,
        chars: usage.chars,
        words: usage.words,
        spoken_ms: usage.spoken_ms,
        saved_ms: usage.saved_ms(settings.typing_cpm),
        cost: priced(&provider_tokens(rows.iter()), &settings.prices),
    }
}

fn shares(map: BTreeMap<Option<String>, (u64, i64)>, total: u64) -> Vec<Share> {
    let mut out: Vec<Share> = map
        .into_iter()
        .map(|(key, (dictations, chars))| Share {
            key,
            dictations,
            chars,
            share: rate(dictations, total).unwrap_or(0.0),
        })
        .collect();
    out.sort_by(|a, b| {
        b.dictations
            .cmp(&a.dictations)
            .then_with(|| a.key.cmp(&b.key))
    });
    out
}

fn counts(map: BTreeMap<String, u64>) -> Vec<Count> {
    let mut out: Vec<Count> = map
        .into_iter()
        .map(|(key, count)| Count { key, count })
        .collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
    out
}

/// 행(오래된 것부터)과 앞 기간의 행으로 보고서를 만든다.
pub fn compute(
    rows: &[StatsRow],
    previous: Option<(Period, &[StatsRow])>,
    request: &StatsRequest,
    settings: &StatsSettings,
    tz: &TimeZone,
) -> StatsReport {
    let delivered_rows: Vec<&StatsRow> = rows.iter().filter(|r| delivered(r.status)).collect();
    let period = request.period;

    // 사용량·절약.
    let mut usage = Usage::default();
    for r in &delivered_rows {
        usage.add(r);
    }
    let cpm = settings.typing_cpm;
    let saved = Saved {
        saved_ms: usage.saved_ms(cpm),
        typing_ms: typing_ms(usage.measured_chars, cpm),
        spoken_ms: usage.spoken_ms,
        wait_ms: usage.wait_ms,
        preview_ms: usage.preview_ms,
        typing_cpm: cpm,
        formula: SAVED_FORMULA,
        unmeasured: usage.unmeasured,
    };

    // 패턴.
    let mut heat: BTreeMap<(i8, i8), u64> = BTreeMap::new();
    let mut profiles: BTreeMap<Option<String>, (u64, i64)> = BTreeMap::new();
    let mut apps: BTreeMap<Option<String>, (u64, i64)> = BTreeMap::new();
    for r in &delivered_rows {
        let zoned = timestamp(r.created_at).to_zoned(tz.clone());
        *heat
            .entry((zoned.weekday().to_monday_one_offset(), zoned.hour()))
            .or_default() += 1;
        let p = profiles.entry(r.profile_id.clone()).or_default();
        p.0 += 1;
        p.1 += r.final_chars;
        let a = apps.entry(r.app_id.clone()).or_default();
        a.0 += 1;
        a.1 += r.final_chars;
    }
    let pattern = Pattern {
        heatmap: heat
            .into_iter()
            .map(|((weekday, hour), dictations)| HeatCell {
                weekday,
                hour,
                dictations,
            })
            .collect(),
        profiles: shares(profiles, usage.dictations),
        apps: shares(apps, usage.dictations),
    };

    // 품질.
    let mut quality = Quality {
        dictations: usage.dictations,
        corrected: usage.corrected,
        correction_rate: rate(usage.corrected, usage.dictations),
        preview: 0,
        preview_edited: 0,
        preview_edit_rate: None,
        preview_unmeasured: 0,
        tone_checked: 0,
        tone_changed: 0,
        tone_change_rate: None,
        guard_checked: 0,
        guard_failed: 0,
        guard_fail_rate: None,
        profiles: Vec::new(),
    };
    let mut profile_tone: BTreeMap<Option<String>, (u64, u64, u64)> = BTreeMap::new();
    for r in &delivered_rows {
        let entry = profile_tone.entry(r.profile_id.clone()).or_default();
        entry.0 += 1;
        if tone_checked(r) {
            entry.1 += 1;
            entry.2 += u64::from(tone_changed(r));
        }
        if r.output_mode == Some(OutputMode::Preview) && !measured(r) {
            quality.preview_unmeasured += 1;
        } else if r.output_mode == Some(OutputMode::Preview) {
            quality.preview += 1;
            quality.preview_edited += u64::from(r.preview_edit_count.is_some_and(|n| n > 0));
        }
        if tone_checked(r) {
            quality.tone_checked += 1;
            quality.tone_changed += u64::from(tone_changed(r));
        }
        let (checked, failed) = guard(r);
        quality.guard_checked += u64::from(checked);
        quality.guard_failed += u64::from(failed);
    }
    quality.preview_edit_rate = rate(quality.preview_edited, quality.preview);
    quality.tone_change_rate = rate(quality.tone_changed, quality.tone_checked);
    quality.guard_fail_rate = rate(quality.guard_failed, quality.guard_checked);
    quality.profiles = profile_tone
        .into_iter()
        .map(|(profile_id, (dictations, checked, changed))| ProfileTone {
            profile_id,
            dictations,
            tone_checked: checked,
            tone_changed: changed,
            tone_change_rate: rate(changed, checked),
        })
        .collect();
    quality.profiles.sort_by(|a, b| {
        b.dictations
            .cmp(&a.dictations)
            .then_with(|| a.profile_id.cmp(&b.profile_id))
    });

    // 속도.
    let spread = |values: Vec<i64>| {
        let mut values = values;
        values.sort_unstable();
        Spread {
            n: values.len() as u64,
            p50: percentile(&values, 0.5),
            p90: percentile(&values, 0.9),
        }
    };
    let speed = Speed {
        target_ms: TARGET_LATENCY_MS,
        latency_ms: spread(delivered_rows.iter().filter_map(|r| r.latency_ms).collect()),
        stt_tail_ms: spread(
            delivered_rows
                .iter()
                .filter_map(|r| r.stt_tail_ms)
                .collect(),
        ),
        llm_ms: spread(
            delivered_rows
                .iter()
                .filter(|r| llm_sent(r))
                .filter_map(|r| r.llm_ms)
                .collect(),
        ),
    };

    // 안정성(모든 발화).
    let mut statuses: BTreeMap<String, u64> = BTreeMap::new();
    let mut reasons: BTreeMap<String, u64> = BTreeMap::new();
    let mut stability = Stability {
        utterances: rows.len() as u64,
        statuses: Vec::new(),
        llm_called: 0,
        fallback: 0,
        fallback_rate: None,
        reasons: Vec::new(),
        provider_failures: 0,
        insert_unconfirmed: 0,
        insert_failed: 0,
    };
    for r in rows {
        *statuses.entry(r.status.as_str().to_owned()).or_default() += 1;
        if let Some(reason) = &r.llm_skipped_reason {
            *reasons.entry(reason.clone()).or_default() += 1;
        }
        stability.llm_called += u64::from(llm_called(r));
        stability.fallback += u64::from(is_fallback(r));
        stability.provider_failures += u64::from(provider_failure(r));
        stability.insert_unconfirmed += u64::from(r.status == UtteranceStatus::InsertUnconfirmed);
        stability.insert_failed += u64::from(r.status == UtteranceStatus::InsertFailed);
    }
    stability.statuses = counts(statuses);
    stability.reasons = counts(reasons);
    stability.fallback_rate = rate(stability.fallback, stability.llm_called);

    // 비용(모든 발화).
    let mut by_model: BTreeMap<(String, Option<String>), Tokens> = BTreeMap::new();
    for r in rows {
        if let Some(provider) = &r.llm_provider {
            by_model
                .entry((provider.clone(), r.llm_model.clone()))
                .or_default()
                .add(r);
        }
    }
    let providers: Vec<ProviderCost> = by_model
        .into_iter()
        .map(|((provider, model), tokens)| {
            let price = settings.prices.get(&provider).cloned();
            ProviderCost {
                cost: price
                    .as_ref()
                    .map(|p| token_cost(tokens.input, tokens.output, p)),
                currency: price.as_ref().and_then(|p| p.currency.clone()),
                price,
                provider,
                model,
                utterances: tokens.utterances,
                input_tokens: tokens.input,
                output_tokens: tokens.output,
                missing_tokens: tokens.missing,
            }
        })
        .collect();
    let total = priced(&provider_tokens(rows.iter()), &settings.prices);
    let cost = Cost {
        providers,
        total: total.clone(),
    };

    // 사전.
    let rule_hits = tally_hits(
        delivered_rows
            .iter()
            .map(|r| r.dictionary_hits_json.as_ref()),
    );
    let mut top: Vec<RuleHits> = rule_hits
        .iter()
        .map(|(pattern, hits)| RuleHits {
            pattern: pattern.clone(),
            hits: *hits,
        })
        .collect();
    top.sort_by(|a, b| b.hits.cmp(&a.hits).then_with(|| a.pattern.cmp(&b.pattern)));
    top.truncate(TOP_RULES);
    let dictionary = DictionaryView {
        rules: settings.replacements.len(),
        top,
        unused: settings
            .replacements
            .iter()
            .filter(|p| !rule_hits.contains_key(*p))
            .cloned()
            .collect(),
    };

    // 일별.
    let daily = daily(rows, period, tz);

    // 앱·프로필별.
    let mut pairs: BTreeMap<(Option<String>, Option<String>), Usage> = BTreeMap::new();
    for r in &delivered_rows {
        pairs
            .entry((r.app_id.clone(), r.profile_id.clone()))
            .or_default()
            .add(r);
    }
    let mut by_app_profile: Vec<AppProfileRow> = pairs
        .into_iter()
        .map(|((app_id, profile_id), usage)| AppProfileRow {
            app_id,
            profile_id,
            dictations: usage.dictations,
            chars: usage.chars,
            corrected: usage.corrected,
            correction_rate: rate(usage.corrected, usage.dictations),
            latency_avg_ms: (!usage.latencies.is_empty())
                .then(|| usage.latencies.iter().sum::<i64>() / usage.latencies.len() as i64),
        })
        .collect();
    by_app_profile.sort_by(|a, b| {
        b.dictations
            .cmp(&a.dictations)
            .then_with(|| a.app_id.cmp(&b.app_id))
            .then_with(|| a.profile_id.cmp(&b.profile_id))
    });

    let groups = request.group_by.map(|by| Groups {
        by: by.as_str(),
        rows: groups(rows, by, settings, tz),
    });

    StatsReport {
        period: PeriodView {
            since_ms: period.since.map(|t| t.0),
            until_ms: period.until.0,
            since: period.since.map(|t| local_rfc3339(t, tz)),
            until: local_rfc3339(period.until, tz),
            timezone: zone_name(tz, period.until),
        },
        filters: Filters {
            profile: request.profile.clone(),
            app: request.app.clone(),
        },
        settings: SettingsView {
            typing_cpm: cpm,
            priced_providers: settings.prices.keys().cloned().collect(),
        },
        summary: Summary {
            dictations: usage.dictations,
            chars: usage.chars,
            words: usage.words,
            spoken_ms: usage.spoken_ms,
            saved_ms: saved.saved_ms,
            cost: total,
        },
        previous: previous.map(|(p, rows)| PreviousView {
            since_ms: p.since.map_or(i64::MIN, |t| t.0),
            until_ms: p.until.0,
            summary: summary(rows, settings),
        }),
        saved,
        pattern,
        quality,
        speed,
        stability,
        cost,
        dictionary,
        daily,
        by_app_profile,
        groups,
    }
}

/// 일별 칸: 기간 첫날(시작이 없으면 첫 행의 날)부터 끝 직전 시각의 날까지 빠짐없이.
fn daily(rows: &[StatsRow], period: Period, tz: &TimeZone) -> Vec<Day> {
    let first = match period.since {
        Some(since) => Some(local_date(since, tz)),
        None => rows.first().map(|r| local_date(r.created_at, tz)),
    };
    let Some(first) = first else {
        return Vec::new();
    };
    let last = local_date(UnixMillis(period.until.0.saturating_sub(1)), tz);

    #[derive(Default)]
    struct Bucket {
        usage: Usage,
        profiles: BTreeMap<Option<String>, i64>,
        tone_checked: u64,
        tone_changed: u64,
        llm_called: u64,
        fallback: u64,
    }
    let mut buckets: BTreeMap<Date, Bucket> = BTreeMap::new();
    for r in rows {
        let bucket = buckets.entry(local_date(r.created_at, tz)).or_default();
        bucket.llm_called += u64::from(llm_called(r));
        bucket.fallback += u64::from(is_fallback(r));
        if !delivered(r.status) {
            continue;
        }
        bucket.usage.add(r);
        *bucket.profiles.entry(r.profile_id.clone()).or_default() += r.final_chars;
        if tone_checked(r) {
            bucket.tone_checked += 1;
            bucket.tone_changed += u64::from(tone_changed(r));
        }
    }

    let mut out = Vec::new();
    let mut date = first;
    while date <= last {
        let mut bucket = buckets.remove(&date).unwrap_or_default();
        let (p50, p90) = bucket.usage.spread();
        out.push(Day {
            date: date.to_string(),
            dictations: bucket.usage.dictations,
            chars: bucket.usage.chars,
            by_profile: bucket
                .profiles
                .into_iter()
                .map(|(profile_id, chars)| ProfileChars { profile_id, chars })
                .collect(),
            latency_p50_ms: p50,
            latency_p90_ms: p90,
            correction_rate: rate(bucket.usage.corrected, bucket.usage.dictations),
            tone_change_rate: rate(bucket.tone_changed, bucket.tone_checked),
            fallback_rate: rate(bucket.fallback, bucket.llm_called),
        });
        match date.tomorrow() {
            Ok(next) => date = next,
            Err(_) => break,
        }
    }
    out
}

fn groups(rows: &[StatsRow], by: GroupBy, settings: &StatsSettings, tz: &TimeZone) -> Vec<Group> {
    let key = |r: &StatsRow| -> Option<String> {
        match by {
            GroupBy::Day => Some(local_date(r.created_at, tz).to_string()),
            GroupBy::Profile => r.profile_id.clone(),
            GroupBy::App => r.app_id.clone(),
            GroupBy::Provider => r.llm_provider.clone(),
        }
    };
    let mut buckets: BTreeMap<Option<String>, Vec<&StatsRow>> = BTreeMap::new();
    for r in rows {
        buckets.entry(key(r)).or_default().push(r);
    }
    let mut out: Vec<Group> = buckets
        .into_iter()
        .map(|(key, rows)| {
            let mut usage = Usage::default();
            for r in rows.iter().filter(|r| delivered(r.status)) {
                usage.add(r);
            }
            let tokens = provider_tokens(rows.iter().copied());
            let (p50, p90) = usage.spread();
            Group {
                key,
                dictations: usage.dictations,
                chars: usage.chars,
                words: usage.words,
                spoken_ms: usage.spoken_ms,
                saved_ms: usage.saved_ms(settings.typing_cpm),
                corrected: usage.corrected,
                correction_rate: rate(usage.corrected, usage.dictations),
                latency_p50_ms: p50,
                latency_p90_ms: p90,
                input_tokens: tokens.values().map(|t| t.input).sum(),
                output_tokens: tokens.values().map(|t| t.output).sum(),
                cost: priced(&tokens, &settings.prices),
            }
        })
        .collect();
    if by != GroupBy::Day {
        out.sort_by(|a, b| {
            b.dictations
                .cmp(&a.dictations)
                .then_with(|| a.key.cmp(&b.key))
        });
    }
    out
}
