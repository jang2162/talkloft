//! 설정 창 「통계」 탭(stats-dashboard.md 「화면」, D-18). 계산은 core [`talkloft_core::stats`] 가 한다 — `talkloft stats
//! --json`·MCP `get_stats` 와 같은 값이다.
//!
//! 화면은 범위 종류(오늘·7일·30일·전체·직접 지정)만 보내고, 경계는 여기서 이 기기의 시간대로 정한다. 결과는 JSON 문자열로
//! 돌려준다(화면이 `statsLogic.ts` 의 타입으로 읽는다). 결과에는 받아쓴 텍스트가 없다(수·앱 ID·프로필 ID·제공자·치환 규칙).

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Deserialize;
use specta::Type;
use talkloft_config::ConfigSet;
use talkloft_core::stats::{self, Range, StatsRequest, StatsSettings};
use talkloft_store::{StatsQuery, StatsRow, Store, UnixMillis};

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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use talkloft_store::{
        NewUtterance, SensitiveText, UtteranceFields, UtteranceId, UtteranceStatus,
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
}
