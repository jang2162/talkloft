//! 설정 창 「통계」 탭(stats-dashboard.md 「화면」, D-18). 계산은 core [`talkloft_core::stats`] 가 한다 — `talkloft stats
//! --json`·MCP `get_stats` 와 같은 값이다.
//!
//! 화면은 범위 종류(오늘·7일·30일·전체·직접 지정)만 보내고, 경계는 여기서 이 기기의 시간대로 정한다. 결과는 JSON 문자열로
//! 돌려준다(화면이 `statsLogic.ts` 의 타입으로 읽는다). 결과에는 받아쓴 텍스트가 없다(수·앱 ID·프로필 ID·제공자·치환 규칙).

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde::Serialize;
use specta::Type;
use talkloft_config::ConfigSet;
use talkloft_core::stats::{self, Range, StatsRequest, StatsSettings};
use talkloft_store::{DictionaryHitRow, StatsQuery, StatsRow, Store, UnixMillis};

/// 화면의 기간 선택.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StatsRange {
    Today,
    /// 오늘을 포함한 달력 `days` 일.
    Days {
        days: u32,
    },
    All,
    /// 시작일·끝일(`YYYY-MM-DD`, 둘 다 포함).
    Custom {
        from: String,
        to: String,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum StatsError {
    /// 직접 지정한 날짜를 읽지 못했거나 끝일이 시작일보다 앞이다.
    #[error("기간이 올바르지 않다: {0}")]
    BadPeriod(String),
    #[error("기록 DB 오류: {0}")]
    Store(#[from] talkloft_store::Error),
}

impl StatsRange {
    fn to_core(&self) -> Result<Range, StatsError> {
        let date = |text: &str| {
            text.trim()
                .parse::<Date>()
                .map_err(|_| StatsError::BadPeriod(format!("`{text}` 는 YYYY-MM-DD 날짜가 아니다")))
        };
        Ok(match self {
            Self::Today => Range::Today,
            Self::Days { days } => Range::Days(*days),
            Self::All => Range::All,
            Self::Custom { from, to } => Range::Custom {
                from: date(from)?,
                to: date(to)?,
            },
        })
    }
}

/// 보고서 JSON. `load` 는 기록 DB 에서 행을 읽는다(앱은 [`Store::stats_rows`]).
pub fn report_json(
    load: impl FnMut(&StatsQuery) -> Result<Vec<StatsRow>, talkloft_store::Error>,
    set: &ConfigSet,
    range: &StatsRange,
    profile: Option<String>,
    app: Option<String>,
    tz: &TimeZone,
    now: UnixMillis,
) -> Result<String, StatsError> {
    let range = range.to_core()?;
    let period = range.resolve(now, tz).map_err(StatsError::BadPeriod)?;
    let previous = range.previous(now, tz).map_err(StatsError::BadPeriod)?;
    let request = StatsRequest {
        period,
        previous,
        profile: profile.filter(|p| !p.is_empty()),
        app: app.filter(|a| !a.is_empty()),
        group_by: None,
    };
    let report = stats::report_with(load, &request, &StatsSettings::from_config(set), tz)?;
    Ok(report.to_json().to_string())
}

/// 앱의 기록 DB 로 [`report_json`].
pub fn report_from_store(
    store: &Store,
    set: &ConfigSet,
    range: &StatsRange,
    profile: Option<String>,
    app: Option<String>,
) -> Result<String, StatsError> {
    report_json(
        |query| store.stats_rows(query),
        set,
        range,
        profile,
        app,
        &TimeZone::system(),
        UnixMillis::now(),
    )
}

/// 사전 화면이 규칙 행 끝에 보이는 적용 횟수의 기간(D-68 「사전」). 통계 화면 「30일」과 같은 범위라 두 화면의 수가 같다.
pub const RULE_HITS_DAYS: u32 = 30;

/// 치환 규칙 하나의 최근 30일([`RULE_HITS_DAYS`]) 적용 횟수. 지금 설정의 규칙 순서대로, 0회도 싣는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RuleHitsView {
    #[serde(rename = "match")]
    pub pattern: String,
    pub hits: u32,
}

/// 규칙별 횟수. 셈은 core [`stats::rule_hits`](통계 보고서의 사전 지표와 같은 판정)다. `load` 는 기록 DB 에서 맞은 규칙이
/// 있는 행을 읽는다(앱은 [`Store::dictionary_hit_rows`]). 찾을 말을 바꾼 규칙은 새 `match` 로 맞은 것부터 센다 — 기록은
/// 맞은 때의 `match` 문자열만 갖는다.
pub fn rule_hits(
    load: impl FnOnce(&StatsQuery) -> Result<Vec<DictionaryHitRow>, talkloft_store::Error>,
    set: &ConfigSet,
    tz: &TimeZone,
    now: UnixMillis,
) -> Result<Vec<RuleHitsView>, StatsError> {
    let period = Range::Days(RULE_HITS_DAYS)
        .resolve(now, tz)
        .map_err(StatsError::BadPeriod)?;
    let rows = load(&StatsQuery {
        since: period.since,
        until: Some(period.until),
        profile: None,
        app: None,
    })?;
    let replacements = StatsSettings::from_config(set).replacements;
    Ok(stats::rule_hits(&rows, &replacements)
        .into_iter()
        .map(|r| RuleHitsView {
            pattern: r.pattern,
            hits: u32::try_from(r.hits).unwrap_or(u32::MAX),
        })
        .collect())
}

/// 앱의 기록 DB 로 [`rule_hits`].
pub fn rule_hits_from_store(
    store: &Store,
    set: &ConfigSet,
) -> Result<Vec<RuleHitsView>, StatsError> {
    rule_hits(
        |query| store.dictionary_hit_rows(query),
        set,
        &TimeZone::system(),
        UnixMillis::now(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use talkloft_store::{
        DictionaryHitRow, NewUtterance, SensitiveText, UtteranceFields, UtteranceId,
        UtteranceStatus,
    };

    /// 그 OS 기본 설정(파일이 없으면 기본 파일 내용을 쓴다).
    fn set() -> ConfigSet {
        ConfigSet::from_sources(
            &talkloft_config::Sources::default(),
            talkloft_config::Platform::MacOs,
        )
        .unwrap()
        .value
    }

    #[test]
    fn range_from_the_screen() {
        let range: StatsRange = serde_json::from_str(r#"{"kind":"days","days":7}"#).unwrap();
        assert_eq!(range, StatsRange::Days { days: 7 });
        let bad = StatsRange::Custom {
            from: "2026-11-03".into(),
            to: "2026-11-01".into(),
        };
        let err = report_json(
            |_| Ok(Vec::new()),
            &set(),
            &bad,
            None,
            None,
            &TimeZone::UTC,
            UnixMillis(0),
        );
        assert!(matches!(err, Err(StatsError::BadPeriod(_))));
        let bad = StatsRange::Custom {
            from: "어제".into(),
            to: "2026-11-01".into(),
        };
        assert!(matches!(
            report_json(
                |_| Ok(Vec::new()),
                &set(),
                &bad,
                None,
                None,
                &TimeZone::UTC,
                UnixMillis(0)
            ),
            Err(StatsError::BadPeriod(_))
        ));
    }

    #[test]
    fn previous_of_today_is_yesterday_up_to_the_same_moment() {
        const HOUR: i64 = 3_600_000;
        // 2026-11-02 10:00 UTC. 화면의 「오늘」은 0시~10시, 지난 기간은 어제 0시~어제 10시다.
        let midnight = 1_793_577_600_000;
        let now = UnixMillis(midnight + 10 * HOUR);
        let json = report_json(
            |_| Ok(Vec::new()),
            &set(),
            &StatsRange::Today,
            None,
            None,
            &TimeZone::UTC,
            now,
        )
        .unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["previous"]["since_ms"], midnight - 24 * HOUR);
        assert_eq!(value["previous"]["until_ms"], now.0 - 24 * HOUR);
    }

    #[test]
    fn reads_the_app_store_and_keeps_text_out() {
        let store = Store::open_in_memory().unwrap();
        let device = store.register_device("host").unwrap();
        let mut f = UtteranceFields::new(UtteranceStatus::Inserted);
        f.final_text = Some(SensitiveText::new("비밀 문장 하나"));
        f.profile_id = Some("chat".into());
        store
            .insert_utterance(&NewUtterance {
                id: UtteranceId::new(),
                device_id: device.id,
                fields: f,
            })
            .unwrap();
        let json =
            report_from_store(&store, &set(), &StatsRange::All, Some(String::new()), None).unwrap();
        assert!(!json.contains("비밀"), "{json}");
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["summary"]["dictations"], 1);
        assert_eq!(value["summary"]["chars"], 8);
        assert_eq!(
            value["filters"]["profile"],
            Value::Null,
            "빈 필터는 거르지 않는다"
        );
        let other = report_from_store(
            &store,
            &set(),
            &StatsRange::Today,
            Some("code".into()),
            None,
        )
        .unwrap();
        let value: Value = serde_json::from_str(&other).unwrap();
        assert_eq!(value["summary"]["dictations"], 0);
    }

    #[test]
    fn rule_hits_cover_the_last_30_calendar_days_for_every_current_rule() {
        const DAY: i64 = 86_400_000;
        // 2026-11-02 10:00 UTC. 「최근 30일」은 통계 「30일」과 같이 오늘을 포함한 달력 30일(10-04 0시부터)이다.
        let now = UnixMillis(1_793_577_600_000 + 10 * 3_600_000);
        let first_day = 1_793_577_600_000 - 29 * DAY;
        let mut set = set();
        set.dictionary.replacements = ["깃허브", "도커"]
            .iter()
            .map(|p| talkloft_config::Replacement {
                pattern: (*p).into(),
                to: "x".into(),
                regex: false,
                particles: true,
            })
            .collect();
        let hit = |at: i64| DictionaryHitRow {
            status: UtteranceStatus::Inserted,
            dictionary_hits_json: SensitiveText::new(format!(
                r#"[{{"match":"깃허브","to":"GitHub","at":{at}}}]"#
            )),
        };
        let mut asked = None;
        let got = rule_hits(
            |query| {
                asked = Some(query.clone());
                Ok(vec![hit(first_day), hit(now.0 - 1)])
            },
            &set,
            &TimeZone::UTC,
            now,
        )
        .unwrap();
        let asked = asked.unwrap();
        assert_eq!(asked.since, Some(UnixMillis(first_day)));
        assert_eq!(asked.until, Some(now));
        assert_eq!((asked.profile, asked.app), (None, None), "모든 프로필·앱");
        assert_eq!(
            got,
            vec![
                RuleHitsView {
                    pattern: "깃허브".into(),
                    hits: 2
                },
                RuleHitsView {
                    pattern: "도커".into(),
                    hits: 0
                },
            ]
        );
    }
}
