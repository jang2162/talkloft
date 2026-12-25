//! 통계 기간: CLI·MCP 의 기간 문법과 화면의 범위를 UTC 밀리초 경계로 바꾼다(stats-dashboard.md 「기간」).
//!
//! 기록은 UTC 밀리초다. 날짜로 준 경계는 넘겨받은 시간대(실행하는 기기의 로컬 시간대)의 0시다. core 는 OS 시간대를
//! 읽지 않는다 — 부르는 쪽이 `jiff::tz::TimeZone::system()` 을 넘긴다(규칙 1).

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use talkloft_store::UnixMillis;

use crate::playground::parse_since;

/// 통계를 셀 구간 `[since, until)`. `since` 가 없으면 처음부터다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Period {
    pub since: Option<UnixMillis>,
    pub until: UnixMillis,
}

impl Period {
    /// 같은 길이의 바로 앞 구간. 시작이 없으면(전체) 없다. CLI·MCP 의 기간 문법이 쓴다 — 화면 범위는
    /// [`Range::previous`] 가 달력으로 민다.
    pub fn previous(&self) -> Option<Period> {
        let since = self.since?;
        let length = self.until.0.saturating_sub(since.0);
        Some(Period {
            since: Some(UnixMillis(since.0.saturating_sub(length))),
            until: since,
        })
    }
}

/// 화면의 기간 선택(stats-dashboard.md 「화면」).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    /// 오늘 로컬 0시부터.
    Today,
    /// 오늘을 포함한 달력 `n` 일(그 첫날 로컬 0시부터). 0 은 1 로 본다.
    Days(u32),
    /// 처음부터.
    All,
    /// 시작일 0시부터 끝일을 포함해(다음 날 0시까지).
    Custom { from: Date, to: Date },
}

impl Range {
    /// `now` 와 시간대로 경계를 정한다. 끝은 지금이다(직접 지정은 끝일 다음 날 0시).
    pub fn resolve(self, now: UnixMillis, tz: &TimeZone) -> Result<Period, String> {
        let today = local_date(now, tz);
        let until = now;
        let period = match self {
            Range::Today => Period {
                since: Some(start_of(today, tz)?),
                until,
            },
            Range::Days(n) => {
                let first = days_before(today, i64::from(n.max(1) - 1))?;
                Period {
                    since: Some(start_of(first, tz)?),
                    until,
                }
            }
            Range::All => Period { since: None, until },
            Range::Custom { from, to } => {
                if to < from {
                    return Err(format!("끝일 {to}이 시작일 {from}보다 앞입니다"));
                }
                Period {
                    since: Some(start_of(from, tz)?),
                    until: start_of(next_day(to)?, tz)?,
                }
            }
        };
        Ok(period)
    }

    /// 「지난 기간 대비」의 지난 기간: 한 기간 앞의 같은 시점까지(stats-dashboard.md 「화면」).
    ///
    /// - 오늘(0시~지금) → 어제 0시~어제의 같은 시각.
    /// - `n` 일 → 시작과 끝을 달력 `n` 일 앞으로 민 구간(끝은 `n` 일 앞의 같은 시각).
    /// - 직접 지정(`d` 일) → 바로 앞의 달력 `d` 일.
    /// - 전체 → 없다.
    ///
    /// 날짜는 로컬 달력으로 민다. 서머타임이 끼면 시간 길이가 아니라 벽시계 시각이 같다(어제 10시는 어제의 10시).
    pub fn previous(self, now: UnixMillis, tz: &TimeZone) -> Result<Option<Period>, String> {
        let today = local_date(now, tz);
        let previous = match self {
            Range::All => return Ok(None),
            Range::Today => Period {
                since: Some(start_of(days_before(today, 1)?, tz)?),
                until: wall_clock_days_before(now, 1, tz)?,
            },
            Range::Days(n) => {
                let n = n.max(1);
                let first = days_before(today, i64::from(n - 1))?;
                Period {
                    since: Some(start_of(days_before(first, i64::from(n))?, tz)?),
                    until: wall_clock_days_before(now, i64::from(n), tz)?,
                }
            }
            Range::Custom { from, to } => {
                if to < from {
                    return Err(format!("끝일 {to}이 시작일 {from}보다 앞입니다"));
                }
                let days = from
                    .until(to)
                    .map_err(|e| format!("기간을 계산하지 못했습니다: {e}"))?
                    .get_days();
                Period {
                    since: Some(start_of(days_before(from, i64::from(days) + 1)?, tz)?),
                    until: start_of(from, tz)?,
                }
            }
        };
        Ok(Some(previous))
    }
}

fn days_before(date: Date, days: i64) -> Result<Date, String> {
    date.checked_sub(jiff::Span::new().days(days))
        .map_err(|e| format!("기간을 계산하지 못했습니다: {e}"))
}

/// 로컬 달력으로 `days` 일 앞의 같은 벽시계 시각.
fn wall_clock_days_before(at: UnixMillis, days: i64, tz: &TimeZone) -> Result<UnixMillis, String> {
    let zoned = timestamp(at)
        .to_zoned(tz.clone())
        .checked_sub(jiff::Span::new().days(days))
        .map_err(|e| format!("기간을 계산하지 못했습니다: {e}"))?;
    Ok(UnixMillis(zoned.timestamp().as_millisecond()))
}

/// CLI `--since`·`--until`, MCP `since`·`until` 의 문법으로 기간을 정한다.
///
/// - 기간(`30m`·`12h`·`7d`·`2w`): 지금부터 거슬러(`traces --since` 와 같은 뜻).
/// - 날짜(`YYYY-MM-DD`): `since` 는 그날 로컬 0시, `until` 은 그날을 포함한다(다음 날 로컬 0시).
///
/// `since` 가 없으면 처음부터, `until` 이 없으면 지금이다.
pub fn parse_period(
    since: Option<&str>,
    until: Option<&str>,
    now: UnixMillis,
    tz: &TimeZone,
) -> Result<Period, String> {
    let since = since
        .map(|text| parse_bound(text, now, tz, Bound::Since))
        .transpose()?;
    let until = match until {
        Some(text) => parse_bound(text, now, tz, Bound::Until)?,
        None => now,
    };
    if let Some(since) = since
        && since >= until
    {
        return Err("`since`가 `until`보다 앞이어야 합니다".to_owned());
    }
    Ok(Period { since, until })
}

#[derive(Clone, Copy)]
enum Bound {
    Since,
    Until,
}

fn parse_bound(
    text: &str,
    now: UnixMillis,
    tz: &TimeZone,
    bound: Bound,
) -> Result<UnixMillis, String> {
    let text = text.trim();
    if let Ok(date) = text.parse::<Date>() {
        return match bound {
            Bound::Since => start_of(date, tz),
            Bound::Until => start_of(next_day(date)?, tz),
        };
    }
    let duration = parse_since(text).map_err(|_| {
        format!("`{text}`는 기간이 아닙니다. 30m, 12h, 7d, 2w처럼 입력하거나 날짜 YYYY-MM-DD로 입력하세요")
    })?;
    let ms = i64::try_from(duration.as_millis()).unwrap_or(i64::MAX);
    Ok(UnixMillis(now.0.saturating_sub(ms)))
}

/// 시각의 로컬 날짜.
pub fn local_date(at: UnixMillis, tz: &TimeZone) -> Date {
    timestamp(at).to_zoned(tz.clone()).date()
}

/// 날짜의 로컬 0시(서머타임으로 0시가 없는 날은 그날 첫 시각).
pub fn start_of(date: Date, tz: &TimeZone) -> Result<UnixMillis, String> {
    let zoned = date
        .to_zoned(tz.clone())
        .and_then(|z| z.start_of_day())
        .map_err(|e| format!("{date}의 0시를 계산하지 못했습니다: {e}"))?;
    Ok(UnixMillis(zoned.timestamp().as_millisecond()))
}

fn next_day(date: Date) -> Result<Date, String> {
    date.tomorrow()
        .map_err(|e| format!("{date} 다음 날을 계산하지 못했습니다: {e}"))
}

/// 밀리초 → `Timestamp`. 범위 밖이면 가장 가까운 끝값.
pub(crate) fn timestamp(at: UnixMillis) -> Timestamp {
    Timestamp::from_millisecond(at.0).unwrap_or(if at.0 < 0 {
        Timestamp::MIN
    } else {
        Timestamp::MAX
    })
}

/// 사람이 읽을 로컬 시각(`2026-11-03T09:00:00+09:00`).
pub(crate) fn local_rfc3339(at: UnixMillis, tz: &TimeZone) -> String {
    timestamp(at)
        .to_zoned(tz.clone())
        .strftime("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
}

/// 결과에 싣는 시간대 이름: IANA 이름, 없으면 지금 오프셋(`+09:00`).
pub(crate) fn zone_name(tz: &TimeZone, now: UnixMillis) -> String {
    match tz.iana_name() {
        Some(name) => name.to_owned(),
        None => timestamp(now)
            .to_zoned(tz.clone())
            .strftime("%:z")
            .to_string(),
    }
}
