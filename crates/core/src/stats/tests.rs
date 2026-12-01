use std::collections::BTreeMap;

use jiff::civil::date;
use jiff::tz::{TimeZone, offset};
use talkloft_store::{
    DictionaryHitRow, OutputMode, SensitiveText, StatsQuery, StatsRow, UnixMillis, UtteranceStatus,
};

use super::*;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

fn seoul() -> TimeZone {
    offset(9).to_time_zone()
}

/// 2026-11-02(월) 00:00 UTC.
const MON_UTC: i64 = 1_793_577_600_000;

fn row(at: i64, status: UtteranceStatus) -> StatsRow {
    StatsRow {
        created_at: UnixMillis(at),
        app_id: Some("com.slack".into()),
        profile_id: Some("chat".into()),
        status,
        final_chars: 0,
        final_words: 0,
        // 이 기기가 쓴 발화는 상태와 상관없이 `audio_ms` 가 있다(D-82, [`measured`]). 받은 발화는 [`received`].
        audio_ms: Some(0),
        latency_ms: None,
        stt_tail_ms: None,
        llm_ms: None,
        preview_ms: None,
        preview_edit_count: None,
        output_mode: None,
        llm_provider: None,
        llm_model: None,
        llm_skipped_reason: None,
        llm_input_tokens: None,
        llm_output_tokens: None,
        tone_shift: None,
        ending_changes: None,
        guard_json: None,
        llm_attempts_json: None,
        llm_params_json: None,
        stt_params_json: None,
        dictionary_hits_json: None,
        user_corrected: false,
    }
}

fn typed(at: i64, chars: i64) -> StatsRow {
    let mut r = row(at, UtteranceStatus::Inserted);
    r.final_chars = chars;
    r.final_words = 1;
    r
}

/// 다른 기기에서 받은 발화(D-71 작업 D): 동기화하는 열(결과 글·상태·앱·프로필·`output_mode`·시각)만 있고 재는 값이 비었다.
fn received(at: i64, chars: i64) -> StatsRow {
    let mut r = typed(at, chars);
    r.audio_ms = None;
    r
}

fn settings() -> StatsSettings {
    StatsSettings {
        typing_cpm: 300,
        prices: BTreeMap::new(),
        replacements: Vec::new(),
    }
}

fn request(since: Option<i64>, until: i64) -> StatsRequest {
    let period = Period {
        since: since.map(UnixMillis),
        until: UnixMillis(until),
    };
    StatsRequest {
        period,
        previous: period.previous(),
        profile: None,
        app: None,
        group_by: None,
    }
}

fn run(rows: &[StatsRow], req: &StatsRequest, settings: &StatsSettings) -> StatsReport {
    compute(rows, None, req, settings, &seoul())
}

#[test]
fn percentile_is_nearest_rank() {
    let values = [100, 200, 300, 400, 500, 600, 700, 800, 900, 1000];
    assert_eq!(percentile(&values, 0.5), Some(500));
    assert_eq!(percentile(&values, 0.9), Some(900));
    assert_eq!(percentile(&[10, 20, 30, 40], 0.5), Some(20));
    assert_eq!(percentile(&[10, 20, 30, 40], 0.9), Some(40));
    assert_eq!(percentile(&[7], 0.9), Some(7));
    // n=7, q=0.9: 최근접 순위는 ⌈6.3⌉ = 7번째다(반올림이면 6번째로 갈린다).
    assert_eq!(
        percentile(&[10, 20, 30, 40, 50, 60, 70], 0.9),
        Some(70),
        "최근접 순위는 올림이다"
    );
    assert_eq!(percentile(&[], 0.5), None);
}

#[test]
fn undelivered_utterances_are_left_out_of_usage_but_counted_for_stability() {
    let mut rows = vec![typed(MON_UTC, 10)];
    for status in [
        UtteranceStatus::Cancelled,
        UtteranceStatus::Failed,
        UtteranceStatus::Empty,
    ] {
        let mut r = row(MON_UTC + 1, status);
        r.final_chars = 99;
        r.audio_ms = Some(5_000);
        rows.push(r);
    }
    let mut clip = typed(MON_UTC + 2, 5);
    clip.status = UtteranceStatus::ClipboardOnly;
    rows.push(clip);
    let mut unconfirmed = typed(MON_UTC + 3, 1);
    unconfirmed.status = UtteranceStatus::InsertUnconfirmed;
    rows.push(unconfirmed);
    // 앱이 넣지 못했다고 알린 발화는 넣을 글이 있어도 입력 성공이 아니다(D-78).
    let mut not_inserted = typed(MON_UTC + 4, 7);
    not_inserted.status = UtteranceStatus::InsertFailed;
    not_inserted.audio_ms = Some(5_000);
    rows.push(not_inserted);

    let report = run(&rows, &request(None, MON_UTC + DAY), &settings());
    assert_eq!(report.summary.dictations, 3);
    assert_eq!(report.summary.chars, 16);
    assert_eq!(
        report.summary.spoken_ms, 0,
        "취소·실패·빈 발화의 말한 시간은 빠진다"
    );
    assert_eq!(report.stability.utterances, 7);
    assert_eq!(report.stability.insert_unconfirmed, 1);
    assert_eq!(report.stability.insert_failed, 1);
    let status = |key: &str| {
        report
            .stability
            .statuses
            .iter()
            .find(|c| c.key == key)
            .map(|c| c.count)
    };
    assert_eq!(status("cancelled"), Some(1));
    assert_eq!(status("failed"), Some(1));
    assert_eq!(status("empty"), Some(1));
    assert_eq!(status("insert_failed"), Some(1));
}

#[test]
fn saved_time_follows_the_formula() {
    // 600 글자 ÷ 300 cpm = 2분 = 120000 ms. 빼는 것: 말한 10000 + 대기 1500 + 미리보기 2500.
    let mut r = typed(MON_UTC, 600);
    r.audio_ms = Some(10_000);
    r.latency_ms = Some(1_500);
    r.preview_ms = Some(2_500);
    let report = run(&[r], &request(None, MON_UTC + DAY), &settings());
    assert_eq!(report.saved.typing_ms, 120_000);
    assert_eq!(report.saved.saved_ms, 120_000 - 10_000 - 1_500 - 2_500);
    assert_eq!(report.summary.saved_ms, report.saved.saved_ms);

    // 타이핑 속도를 바꾸면 따라 바뀐다.
    let fast = StatsSettings {
        typing_cpm: 600,
        ..settings()
    };
    let mut r = typed(MON_UTC, 600);
    r.audio_ms = Some(10_000);
    let report = run(&[r], &request(None, MON_UTC + DAY), &fast);
    assert_eq!(report.saved.saved_ms, 60_000 - 10_000);
}

#[test]
fn received_utterances_are_left_out_of_saved_time_but_counted_for_usage() {
    // D-82: 받은 발화의 빈 재는 값을 0 으로 더하면 그 글자의 타이핑 추정만 남아 절약한 시간이 부푼다.
    let mut own = typed(MON_UTC, 600);
    own.audio_ms = Some(10_000);
    own.latency_ms = Some(1_500);
    let theirs = received(MON_UTC + 1, 900);
    let mut theirs_corrected = received(MON_UTC + 2, 300);
    theirs_corrected.user_corrected = true;
    let report = run(
        &[own, theirs, theirs_corrected],
        &request(None, MON_UTC + DAY),
        &settings(),
    );

    assert_eq!(
        report.saved.typing_ms, 120_000,
        "받은 발화의 글자는 타이핑 추정에 들지 않는다"
    );
    assert_eq!(report.saved.saved_ms, 120_000 - 10_000 - 1_500);
    assert_eq!(report.summary.saved_ms, report.saved.saved_ms);
    assert_eq!(report.saved.unmeasured, 2);
    // 횟수·글자 수·수정 비율·패턴에는 그대로 든다.
    assert_eq!(report.summary.dictations, 3);
    assert_eq!(report.summary.chars, 1_800);
    assert_eq!(report.quality.corrected, 1);
    assert_eq!(report.quality.dictations, 3);
    assert_eq!(report.pattern.profiles[0].dictations, 3);
    assert_eq!(report.daily[0].chars, 1_800);
    // 지난 기간·묶음도 같은 식을 쓴다.
    let mut by = request(None, MON_UTC + DAY);
    by.group_by = Some(GroupBy::Profile);
    let report = compute(
        &[typed(MON_UTC, 600), received(MON_UTC + 1, 900)],
        Some((
            Period {
                since: Some(UnixMillis(MON_UTC - DAY)),
                until: UnixMillis(MON_UTC),
            },
            &[received(MON_UTC - HOUR, 900)],
        )),
        &by,
        &settings(),
        &seoul(),
    );
    assert_eq!(report.groups.as_ref().unwrap().rows[0].saved_ms, 120_000);
    assert_eq!(report.groups.as_ref().unwrap().rows[0].chars, 1_500);
    let previous = report.previous.unwrap().summary;
    assert_eq!((previous.dictations, previous.saved_ms), (1, 0));
}

#[test]
fn own_utterances_keep_counting_empty_values_as_zero() {
    // 미리보기(D-19) 이전 기록은 미리보기 열만 비었고, 이 기기의 발화는 지연이 비어도 `audio_ms` 가 있다 — 받은 발화가
    // 아니므로 지금처럼 빈 값을 0 으로 센다.
    let mut old = typed(MON_UTC, 600);
    old.audio_ms = Some(10_000);
    let report = run(&[old], &request(None, MON_UTC + DAY), &settings());
    assert_eq!(report.saved.unmeasured, 0);
    assert_eq!(report.saved.saved_ms, 120_000 - 10_000);
    assert_eq!(report.quality.preview_unmeasured, 0);
}

#[test]
fn days_and_heatmap_use_local_time() {
    // 서울(+9): UTC 14:59 는 월요일 23시, UTC 15:00 은 화요일 0시.
    let rows = vec![
        typed(MON_UTC + 14 * HOUR + 59 * 60_000, 3),
        typed(MON_UTC + 15 * HOUR, 4),
    ];
    let since = start_of(date(2026, 11, 2), &seoul()).unwrap();
    let report = run(
        &rows,
        &request(Some(since.0), since.0 + 2 * DAY),
        &settings(),
    );
    let days: Vec<(&str, i64)> = report
        .daily
        .iter()
        .map(|d| (d.date.as_str(), d.chars))
        .collect();
    assert_eq!(days, vec![("2026-11-02", 3), ("2026-11-03", 4)]);
    let cells: Vec<(i8, i8)> = report
        .pattern
        .heatmap
        .iter()
        .map(|c| (c.weekday, c.hour))
        .collect();
    assert_eq!(cells, vec![(1, 23), (2, 0)]);
    assert_eq!(report.period.timezone, "+09:00");
}

#[test]
fn days_follow_daylight_saving() {
    // 미국 동부: 2026-11-01 02:00 에 서머타임이 끝나 그날은 25시간이다.
    let tz = TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
    let nov1 = start_of(date(2026, 11, 1), &tz).unwrap();
    let nov2 = start_of(date(2026, 11, 2), &tz).unwrap();
    assert_eq!(nov2.0 - nov1.0, 25 * HOUR);
    // 11-01 의 마지막 시각(24시간 뒤가 아니라 25시간 뒤 직전)은 아직 11-01 이다.
    let rows = vec![typed(nov1.0 + 24 * HOUR + 30 * 60_000, 1)];
    let report = compute(
        &rows,
        None,
        &request(Some(nov1.0), nov2.0),
        &settings(),
        &tz,
    );
    assert_eq!(report.daily.len(), 1);
    assert_eq!(report.daily[0].date, "2026-11-01");
    assert_eq!(report.daily[0].chars, 1);
}

#[test]
fn period_syntax_uses_local_midnight() {
    let tz = seoul();
    let now = UnixMillis(MON_UTC + 3 * HOUR); // 서울 월요일 12시
    let p = parse_period(Some("2026-11-01"), Some("2026-11-01"), now, &tz).unwrap();
    assert_eq!(p.since, Some(UnixMillis(MON_UTC - DAY - 9 * HOUR)));
    assert_eq!(
        p.until,
        UnixMillis(MON_UTC - 9 * HOUR),
        "until 날짜는 그날을 포함한다"
    );
    let p = parse_period(Some("7d"), None, now, &tz).unwrap();
    assert_eq!(p.since, Some(UnixMillis(now.0 - 7 * DAY)));
    assert_eq!(p.until, now);
    assert!(parse_period(Some("yesterday"), None, now, &tz).is_err());
    assert!(parse_period(Some("2026-11-03"), Some("2026-11-02"), now, &tz).is_err());

    let today = Range::Today.resolve(now, &tz).unwrap();
    assert_eq!(today.since, Some(UnixMillis(MON_UTC - 9 * HOUR)));
    let week = Range::Days(7).resolve(now, &tz).unwrap();
    assert_eq!(week.since, Some(UnixMillis(MON_UTC - 9 * HOUR - 6 * DAY)));
    let custom = Range::Custom {
        from: date(2026, 11, 1),
        to: date(2026, 11, 2),
    }
    .resolve(now, &tz)
    .unwrap();
    assert_eq!(custom.until.0 - custom.since.unwrap().0, 2 * DAY);
    assert_eq!(Range::All.resolve(now, &tz).unwrap().since, None);
}

#[test]
fn screen_previous_is_the_same_moment_one_period_back() {
    let tz = seoul();
    let now = UnixMillis(MON_UTC + HOUR); // 서울 월요일 10시
    let midnight = MON_UTC - 9 * HOUR; // 서울 월요일 0시
    let prev = |range: Range| range.previous(now, &tz).unwrap().unwrap();

    // 오늘 0시~10시 → 어제 0시~어제 10시(어제 14시~24시가 아니다).
    assert_eq!(
        prev(Range::Today),
        Period {
            since: Some(UnixMillis(midnight - DAY)),
            until: UnixMillis(now.0 - DAY),
        }
    );
    // 7일(6일 전 0시~지금) → 7일 앞으로 민 같은 구간.
    assert_eq!(
        prev(Range::Days(7)),
        Period {
            since: Some(UnixMillis(midnight - 6 * DAY - 7 * DAY)),
            until: UnixMillis(now.0 - 7 * DAY),
        }
    );
    // 직접 지정 이틀 → 바로 앞 이틀.
    let custom = Range::Custom {
        from: date(2026, 11, 1),
        to: date(2026, 11, 2),
    };
    assert_eq!(
        prev(custom),
        Period {
            since: Some(UnixMillis(midnight - 3 * DAY)),
            until: UnixMillis(midnight - DAY),
        }
    );
    assert_eq!(Range::All.previous(now, &tz).unwrap(), None);

    // 보고서에서: 어제 9시 발화는 지난 기간에 들고 어제 11시 발화는 들지 않는다.
    let rows = [typed(now.0 - DAY - HOUR, 7), typed(now.0 - DAY + HOUR, 100)];
    let period = Range::Today.resolve(now, &tz).unwrap();
    let report = report_with(
        |q: &StatsQuery| -> Result<Vec<StatsRow>, ()> {
            let since = q.since.map_or(i64::MIN, |t| t.0);
            let until = q.until.map_or(i64::MAX, |t| t.0);
            Ok(rows
                .iter()
                .filter(|r| r.created_at.0 >= since && r.created_at.0 < until)
                .cloned()
                .collect())
        },
        &StatsRequest {
            period,
            previous: Range::Today.previous(now, &tz).unwrap(),
            profile: None,
            app: None,
            group_by: None,
        },
        &settings(),
        &tz,
    )
    .unwrap();
    assert_eq!(report.previous.unwrap().summary.chars, 7);
}

#[test]
fn screen_previous_keeps_the_wall_clock_across_daylight_saving() {
    // 미국 동부: 2026-11-01 02:00 에 서머타임이 끝난다(그날은 25시간).
    let tz = TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
    let oct31 = start_of(date(2026, 10, 31), &tz).unwrap();
    let nov1 = start_of(date(2026, 11, 1), &tz).unwrap();
    // 11-01 10:00(EST) 의 「어제 같은 시각」은 10-31 10:00(EDT) 로, 24시간이 아니라 25시간 앞이다.
    let now = UnixMillis(nov1.0 + 11 * HOUR);
    let today = Range::Today.previous(now, &tz).unwrap().unwrap();
    assert_eq!(today.since, Some(oct31));
    assert_eq!(today.until, UnixMillis(oct31.0 + 10 * HOUR));
    // 직접 지정 11-01 하루(25시간) → 10-31 하루(24시간), 같은 시간 길이가 아니다.
    let custom = Range::Custom {
        from: date(2026, 11, 1),
        to: date(2026, 11, 1),
    }
    .previous(now, &tz)
    .unwrap()
    .unwrap();
    assert_eq!(custom.since, Some(oct31));
    assert_eq!(custom.until, nov1);
}

#[test]
fn previous_period_counts_only_the_period_before() {
    let since = MON_UTC;
    let until = MON_UTC + 2 * DAY;
    let rows = [
        typed(MON_UTC - 3 * DAY, 100),
        typed(MON_UTC - DAY, 7),
        typed(MON_UTC + HOUR, 5),
    ];
    let mut queries: Vec<StatsQuery> = Vec::new();
    let report = report_with(
        |q: &StatsQuery| -> Result<Vec<StatsRow>, ()> {
            queries.push(q.clone());
            let since = q.since.map_or(i64::MIN, |t| t.0);
            let until = q.until.map_or(i64::MAX, |t| t.0);
            Ok(rows
                .iter()
                .filter(|r| r.created_at.0 >= since && r.created_at.0 < until)
                .cloned()
                .collect())
        },
        &request(Some(since), until),
        &settings(),
        &seoul(),
    )
    .unwrap();
    assert_eq!(report.summary.chars, 5);
    let previous = report.previous.unwrap();
    assert_eq!(previous.since_ms, MON_UTC - 2 * DAY);
    assert_eq!(previous.until_ms, MON_UTC);
    assert_eq!(
        previous.summary.chars, 7,
        "앞 구간(이틀) 밖의 행은 세지 않는다"
    );
    assert_eq!(queries.len(), 2);

    let all = report_with(
        |_: &StatsQuery| -> Result<Vec<StatsRow>, ()> { Ok(Vec::new()) },
        &request(None, until),
        &settings(),
        &seoul(),
    )
    .unwrap();
    assert!(all.previous.is_none());
}

fn priced_row(at: i64, provider: &str, input: i64, output: i64) -> StatsRow {
    let mut r = typed(at, 1);
    r.llm_provider = Some(provider.into());
    r.llm_model = Some(format!("{provider}-model"));
    r.llm_input_tokens = Some(input);
    r.llm_output_tokens = Some(output);
    r
}

#[test]
fn cost_needs_a_price_otherwise_tokens_only() {
    let mut prices = BTreeMap::new();
    prices.insert(
        "anthropic-fast".to_owned(),
        Price {
            input_per_mtok: 1.0,
            output_per_mtok: 5.0,
            currency: Some("USD".into()),
        },
    );
    let s = StatsSettings {
        prices,
        ..settings()
    };
    let mut failed = priced_row(MON_UTC + 3, "anthropic-fast", 1_000_000, 0);
    failed.status = UtteranceStatus::Failed;
    let mut unreported = priced_row(MON_UTC + 4, "local", 0, 0);
    unreported.llm_input_tokens = None;
    unreported.llm_output_tokens = None;
    let rows = vec![
        priced_row(MON_UTC, "anthropic-fast", 1_000_000, 200_000),
        priced_row(MON_UTC + 1, "local", 500, 50),
        failed,
        unreported,
    ];
    let report = run(&rows, &request(None, MON_UTC + DAY), &s);
    let anthropic = &report.cost.providers[0];
    assert_eq!(anthropic.provider, "anthropic-fast");
    assert_eq!(
        anthropic.input_tokens, 2_000_000,
        "입력이 실패한 발화의 토큰도 쓴 것이다"
    );
    assert_eq!(anthropic.cost, Some(2.0 + 1.0));
    assert_eq!(anthropic.currency.as_deref(), Some("USD"));
    let local = &report.cost.providers[1];
    assert_eq!(local.provider, "local");
    assert_eq!((local.input_tokens, local.output_tokens), (500, 50));
    assert_eq!(local.cost, None, "단가가 없으면 토큰만");
    assert_eq!(local.missing_tokens, 1);
    assert_eq!(
        report.cost.total,
        vec![Money {
            currency: Some("USD".into()),
            amount: 3.0
        }]
    );
}

#[test]
fn quality_rates() {
    let mut corrected = typed(MON_UTC, 1);
    corrected.user_corrected = true;
    let mut preview = typed(MON_UTC + 1, 1);
    preview.output_mode = Some(OutputMode::Preview);
    preview.preview_edit_count = Some(2);
    let mut preview_untouched = typed(MON_UTC + 2, 1);
    preview_untouched.output_mode = Some(OutputMode::Preview);
    preview_untouched.preview_edit_count = Some(0);
    let mut toned = typed(MON_UTC + 3, 1);
    toned.ending_changes = Some(1);
    toned.guard_json = Some(SensitiveText::new(
        r#"[{"passed":false,"provider":"a"},{"passed":true,"provider":"b"}]"#,
    ));
    let mut calm = typed(MON_UTC + 4, 1);
    calm.ending_changes = Some(0);
    calm.guard_json = Some(SensitiveText::new(r#"[{"passed":true,"provider":"a"}]"#));
    let report = run(
        &[corrected, preview, preview_untouched, toned, calm],
        &request(None, MON_UTC + DAY),
        &settings(),
    );
    let q = &report.quality;
    assert_eq!((q.corrected, q.correction_rate), (1, Some(0.2)));
    assert_eq!((q.preview, q.preview_edited), (2, 1));
    assert_eq!(q.preview_unmeasured, 0);
    assert_eq!((q.tone_checked, q.tone_changed), (2, 1));
    assert_eq!((q.guard_checked, q.guard_failed), (2, 1));
    assert_eq!(q.profiles.len(), 1);
    assert_eq!(q.profiles[0].profile_id.as_deref(), Some("chat"));
    assert_eq!(
        (
            q.profiles[0].dictations,
            q.profiles[0].tone_checked,
            q.profiles[0].tone_changed
        ),
        (5, 2, 1)
    );
}

#[test]
fn received_previews_are_left_out_of_the_preview_edit_rate() {
    // D-82: 받은 미리보기 발화는 `output_mode = preview` 만 있고 `preview_edit_count` 가 비었다 — 분모에 넣으면 비율이 준다.
    let mut edited = typed(MON_UTC, 1);
    edited.output_mode = Some(OutputMode::Preview);
    edited.preview_edit_count = Some(1);
    let mut untouched = typed(MON_UTC + 1, 1);
    untouched.output_mode = Some(OutputMode::Preview);
    untouched.preview_edit_count = Some(0);
    let mut theirs = received(MON_UTC + 2, 1);
    theirs.output_mode = Some(OutputMode::Preview);
    let mut theirs_direct = received(MON_UTC + 3, 1);
    theirs_direct.output_mode = Some(OutputMode::Auto);
    let report = run(
        &[edited, untouched, theirs.clone(), theirs, theirs_direct],
        &request(None, MON_UTC + DAY),
        &settings(),
    );
    let q = &report.quality;
    assert_eq!((q.preview, q.preview_edited), (2, 1));
    assert_eq!(q.preview_edit_rate, Some(0.5));
    assert_eq!(q.preview_unmeasured, 2, "미리보기로 간 받은 발화만 센다");
    assert_eq!(q.dictations, 5);
}

#[test]
fn fallback_and_reasons() {
    let mut ok = typed(MON_UTC, 1);
    ok.llm_provider = Some("a".into());
    ok.llm_attempts_json = Some(SensitiveText::new(
        r#"[{"provider":"b","outcome":"timeout"},{"provider":"a","outcome":"ok"}]"#,
    ));
    let mut fell = typed(MON_UTC + 1, 1);
    fell.llm_skipped_reason = Some("fallback_timeout".into());
    let mut short = typed(MON_UTC + 2, 1);
    short.llm_skipped_reason = Some("short_utterance".into());
    let report = run(
        &[ok, fell, short],
        &request(None, MON_UTC + DAY),
        &settings(),
    );
    let s = &report.stability;
    assert_eq!((s.llm_called, s.fallback), (2, 1));
    assert_eq!(s.fallback_rate, Some(0.5));
    assert_eq!(
        s.provider_failures, 2,
        "체인 안에서 실패한 발화도 traces --fallback 처럼 센다"
    );
    let reasons: Vec<(&str, u64)> = s
        .reasons
        .iter()
        .map(|c| (c.key.as_str(), c.count))
        .collect();
    assert_eq!(
        reasons,
        vec![("fallback_timeout", 1), ("short_utterance", 1)]
    );
}

#[test]
fn dictionary_top_and_unused() {
    let mut a = typed(MON_UTC, 1);
    a.dictionary_hits_json = Some(SensitiveText::new(
        r#"[{"match":"깃허브","to":"GitHub","from":"깃허브"},{"match":"깃허브","to":"GitHub","from":"깃허브"}]"#,
    ));
    let mut b = typed(MON_UTC + 1, 1);
    b.dictionary_hits_json = Some(SensitiveText::new(r#"[{"match":"리액트","to":"React"}]"#));
    let mut cancelled = row(MON_UTC + 2, UtteranceStatus::Cancelled);
    cancelled.dictionary_hits_json = Some(SensitiveText::new(r#"[{"match":"쿠버","to":"k8s"}]"#));
    let s = StatsSettings {
        replacements: vec!["깃허브".into(), "쿠버".into(), "도커".into()],
        ..settings()
    };
    let report = run(&[a, b, cancelled], &request(None, MON_UTC + DAY), &s);
    let top: Vec<(&str, u64)> = report
        .dictionary
        .top
        .iter()
        .map(|r| (r.pattern.as_str(), r.hits))
        .collect();
    assert_eq!(top, vec![("깃허브", 2), ("리액트", 1)]);
    assert_eq!(
        report.dictionary.unused,
        vec!["쿠버".to_owned(), "도커".to_owned()]
    );
    assert_eq!(report.dictionary.rules, 3);
}

#[test]
fn rule_hits_count_every_current_rule_in_order_like_the_report() {
    let hit = |status: UtteranceStatus, json: &str| DictionaryHitRow {
        status,
        dictionary_hits_json: SensitiveText::new(json),
    };
    let rows = [
        hit(
            UtteranceStatus::Inserted,
            r#"[{"match":"깃허브","to":"GitHub"},{"match":"깃허브","to":"GitHub"}]"#,
        ),
        hit(
            UtteranceStatus::ClipboardOnly,
            r#"[{"match":"리액트","to":"React"}]"#,
        ),
        hit(
            UtteranceStatus::Cancelled,
            r#"[{"match":"쿠버","to":"k8s"}]"#,
        ),
        hit(
            UtteranceStatus::Inserted,
            r#"[{"match":"지운 규칙","to":"x"}]"#,
        ),
        hit(UtteranceStatus::Inserted, "읽지 못하는 JSON"),
    ];
    let rules = ["쿠버".to_owned(), "리액트".to_owned(), "깃허브".to_owned()];
    let got: Vec<(String, u64)> = rule_hits(&rows, &rules)
        .into_iter()
        .map(|r| (r.pattern, r.hits))
        .collect();
    // 설정 순서 그대로, 0회도 싣는다. 취소된 발화(입력 성공 아님)와 지금 없는 규칙은 세지 않는다.
    assert_eq!(
        got,
        vec![
            ("쿠버".to_owned(), 0),
            ("리액트".to_owned(), 1),
            ("깃허브".to_owned(), 2)
        ]
    );
}

#[test]
fn llm_time_counts_only_utterances_that_sent_a_request() {
    let attempts = |outcomes: &[&str]| {
        let list: Vec<String> = outcomes
            .iter()
            .map(|o| format!(r#"{{"provider":"p","outcome":"{o}","elapsed_ms":0}}"#))
            .collect();
        Some(SensitiveText::new(format!("[{}]", list.join(","))))
    };
    // 요청을 만든 칸만 `llm_params_json` 에 남는다(trace.rs `sent_params`). 하나도 없으면 NULL.
    let sent = Some(r#"[{"provider":"p","params":{"temperature":0}}]"#.to_owned());
    let llm = |i: i64,
               ms: i64,
               provider: Option<&str>,
               reason: Option<&str>,
               outcomes: &[&str],
               params: Option<String>| {
        let mut r = typed(MON_UTC + i, 1);
        r.llm_ms = Some(ms);
        r.llm_provider = provider.map(Into::into);
        r.llm_skipped_reason = reason.map(Into::into);
        r.llm_attempts_json = attempts(outcomes);
        r.llm_params_json = params;
        r
    };
    let rows = [
        llm(0, 900, Some("anthropic"), None, &["ok"], sent.clone()),
        // 보냈지만 실패해 원문으로 입력했다 — 기다린 시간이므로 센다.
        llm(1, 3_000, None, Some("fallback_timeout"), &["timeout"], sent),
        // 체인이 비었다: 요청 없이 0ms.
        llm(2, 0, None, Some("fallback_no_provider"), &[], None),
        // 예산이 끝나 한 칸도 부르지 못했다.
        llm(
            3,
            0,
            None,
            Some("fallback_budget"),
            &["skipped_budget"],
            None,
        ),
        // 키가 없어 요청을 만들지 않았다: 시도는 `auth` 로 남지만 보낸 것은 없다.
        llm(4, 0, None, Some("fallback_auth"), &["auth"], None),
    ];
    let report = run(&rows, &request(None, MON_UTC + DAY), &settings());
    assert_eq!(
        report.speed.llm_ms,
        Spread {
            n: 2,
            p50: Some(900),
            p90: Some(3_000),
        }
    );
    // 안정성의 「LLM 을 부른 발화」는 폴백 사유가 있는 발화를 모두 센다(폴백 비율의 분모) — 백분위보다 넓다.
    assert_eq!(report.stability.llm_called, 5);
}

#[test]
fn speed_spreads_and_daily_fill() {
    let mut rows = Vec::new();
    for (i, ms) in [500, 900, 1_200, 3_000].into_iter().enumerate() {
        let mut r = typed(MON_UTC + i as i64, 1);
        r.latency_ms = Some(ms);
        r.stt_tail_ms = Some(ms / 2);
        rows.push(r);
    }
    let since = start_of(date(2026, 11, 1), &seoul()).unwrap();
    let report = run(
        &rows,
        &request(Some(since.0), since.0 + 3 * DAY),
        &settings(),
    );
    assert_eq!(report.speed.latency_ms.p50, Some(900));
    assert_eq!(report.speed.latency_ms.p90, Some(3_000));
    assert_eq!(report.speed.stt_tail_ms.n, 4);
    assert_eq!(report.speed.llm_ms.p50, None);
    let dates: Vec<&str> = report.daily.iter().map(|d| d.date.as_str()).collect();
    assert_eq!(
        dates,
        vec!["2026-11-01", "2026-11-02", "2026-11-03"],
        "빈 날도 칸이 있다"
    );
    assert_eq!(report.daily[0].dictations, 0);
    assert_eq!(report.daily[1].latency_p50_ms, Some(900));
}

#[test]
fn groups_by_profile() {
    let mut code = typed(MON_UTC, 30);
    code.profile_id = Some("code".into());
    let rows = vec![typed(MON_UTC, 10), typed(MON_UTC + 1, 20), code];
    let mut req = request(None, MON_UTC + DAY);
    req.group_by = Some(GroupBy::Profile);
    let report = run(&rows, &req, &settings());
    let groups = report.groups.unwrap();
    assert_eq!(groups.by, "profile");
    let keys: Vec<(Option<&str>, u64, i64)> = groups
        .rows
        .iter()
        .map(|g| (g.key.as_deref(), g.dictations, g.chars))
        .collect();
    assert_eq!(keys, vec![(Some("chat"), 2, 30), (Some("code"), 1, 30)]);
    assert!(
        run(&rows, &request(None, MON_UTC + DAY), &settings())
            .groups
            .is_none()
    );
    assert!(GroupBy::parse("week").is_err());
}

#[test]
fn json_has_no_text_and_names_the_sections() {
    let report = run(
        &[typed(MON_UTC, 3)],
        &request(None, MON_UTC + DAY),
        &settings(),
    );
    let value = report.to_json();
    for key in [
        "period",
        "filters",
        "settings",
        "summary",
        "previous",
        "saved",
        "pattern",
        "quality",
        "speed",
        "stability",
        "cost",
        "dictionary",
        "daily",
        "by_app_profile",
    ] {
        assert!(value.get(key).is_some(), "{key}");
    }
    assert_eq!(value["saved"]["formula"], SAVED_FORMULA);
}

/// JSON 의 키 경로(배열은 `[]`, 원소들의 키를 합친다).
fn key_paths(value: &Value, prefix: &str, out: &mut std::collections::BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                out.insert(path.clone());
                key_paths(child, &path, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                key_paths(item, &format!("{prefix}[]"), out);
            }
        }
        _ => {}
    }
}

#[test]
fn json_keys_match_the_screen_types() {
    // 앱 화면은 이 JSON 을 손으로 맞춘 타입(`apps/desktop/ui/src/settings/statsLogic.ts` 의 `StatsReport`)으로 읽는다.
    // 이 시험이 실패하면 그 타입도 함께 고친다.
    let mut prices = BTreeMap::new();
    prices.insert(
        "openai".to_owned(),
        Price {
            input_per_mtok: 1.0,
            output_per_mtok: 2.0,
            currency: Some("USD".into()),
        },
    );
    let mut hit = priced_row(MON_UTC, "openai", 10, 5);
    hit.dictionary_hits_json = Some(SensitiveText::new(r#"[{"match":"깃허브","to":"GitHub"}]"#));
    hit.llm_skipped_reason = None;
    let mut fell = typed(MON_UTC + 1, 1);
    fell.llm_skipped_reason = Some("fallback_timeout".into());
    let s = StatsSettings {
        typing_cpm: 300,
        prices,
        replacements: vec!["깃허브".into(), "도커".into()],
    };
    let report = compute(
        &[hit, fell],
        Some((
            Period {
                since: Some(UnixMillis(MON_UTC - DAY)),
                until: UnixMillis(MON_UTC),
            },
            &[],
        )),
        &request(Some(MON_UTC), MON_UTC + DAY),
        &s,
        &seoul(),
    );
    let mut paths = std::collections::BTreeSet::new();
    key_paths(&report.to_json(), "", &mut paths);
    let expected: std::collections::BTreeSet<String> =
        EXPECTED_KEYS.iter().map(|k| (*k).to_owned()).collect();
    let missing: Vec<_> = expected.difference(&paths).collect();
    let extra: Vec<_> = paths.difference(&expected).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "보고서 JSON 키가 바뀌었다 — statsLogic.ts 의 타입도 고친다. 빠짐 {missing:?}, 더해짐 {extra:?}"
    );
}

const EXPECTED_KEYS: &[&str] = &[
    "by_app_profile",
    "by_app_profile[].app_id",
    "by_app_profile[].chars",
    "by_app_profile[].corrected",
    "by_app_profile[].correction_rate",
    "by_app_profile[].dictations",
    "by_app_profile[].latency_avg_ms",
    "by_app_profile[].profile_id",
    "cost",
    "cost.providers",
    "cost.providers[].cost",
    "cost.providers[].currency",
    "cost.providers[].input_tokens",
    "cost.providers[].missing_tokens",
    "cost.providers[].model",
    "cost.providers[].output_tokens",
    "cost.providers[].price",
    "cost.providers[].price.currency",
    "cost.providers[].price.input_per_mtok",
    "cost.providers[].price.output_per_mtok",
    "cost.providers[].provider",
    "cost.providers[].utterances",
    "cost.total",
    "cost.total[].amount",
    "cost.total[].currency",
    "daily",
    "daily[].by_profile",
    "daily[].by_profile[].chars",
    "daily[].by_profile[].profile_id",
    "daily[].chars",
    "daily[].correction_rate",
    "daily[].date",
    "daily[].dictations",
    "daily[].fallback_rate",
    "daily[].latency_p50_ms",
    "daily[].latency_p90_ms",
    "daily[].tone_change_rate",
    "dictionary",
    "dictionary.rules",
    "dictionary.top",
    "dictionary.top[].hits",
    "dictionary.top[].match",
    "dictionary.unused",
    "filters",
    "filters.app",
    "filters.profile",
    "pattern",
    "pattern.apps",
    "pattern.apps[].chars",
    "pattern.apps[].dictations",
    "pattern.apps[].key",
    "pattern.apps[].share",
    "pattern.heatmap",
    "pattern.heatmap[].dictations",
    "pattern.heatmap[].hour",
    "pattern.heatmap[].weekday",
    "pattern.profiles",
    "pattern.profiles[].chars",
    "pattern.profiles[].dictations",
    "pattern.profiles[].key",
    "pattern.profiles[].share",
    "period",
    "period.since",
    "period.since_ms",
    "period.timezone",
    "period.until",
    "period.until_ms",
    "previous",
    "previous.since_ms",
    "previous.summary",
    "previous.summary.chars",
    "previous.summary.cost",
    "previous.summary.dictations",
    "previous.summary.saved_ms",
    "previous.summary.spoken_ms",
    "previous.summary.words",
    "previous.until_ms",
    "quality",
    "quality.corrected",
    "quality.correction_rate",
    "quality.dictations",
    "quality.guard_checked",
    "quality.guard_fail_rate",
    "quality.guard_failed",
    "quality.preview",
    "quality.preview_edit_rate",
    "quality.preview_edited",
    "quality.preview_unmeasured",
    "quality.profiles",
    "quality.profiles[].dictations",
    "quality.profiles[].profile_id",
    "quality.profiles[].tone_change_rate",
    "quality.profiles[].tone_changed",
    "quality.profiles[].tone_checked",
    "quality.tone_change_rate",
    "quality.tone_changed",
    "quality.tone_checked",
    "saved",
    "saved.formula",
    "saved.preview_ms",
    "saved.saved_ms",
    "saved.spoken_ms",
    "saved.typing_cpm",
    "saved.typing_ms",
    "saved.unmeasured",
    "saved.wait_ms",
    "settings",
    "settings.priced_providers",
    "settings.typing_cpm",
    "speed",
    "speed.latency_ms",
    "speed.latency_ms.n",
    "speed.latency_ms.p50",
    "speed.latency_ms.p90",
    "speed.llm_ms",
    "speed.llm_ms.n",
    "speed.llm_ms.p50",
    "speed.llm_ms.p90",
    "speed.stt_tail_ms",
    "speed.stt_tail_ms.n",
    "speed.stt_tail_ms.p50",
    "speed.stt_tail_ms.p90",
    "speed.target_ms",
    "stability",
    "stability.fallback",
    "stability.fallback_rate",
    "stability.insert_failed",
    "stability.insert_unconfirmed",
    "stability.llm_called",
    "stability.provider_failures",
    "stability.reasons",
    "stability.reasons[].count",
    "stability.reasons[].key",
    "stability.statuses",
    "stability.statuses[].count",
    "stability.statuses[].key",
    "stability.utterances",
    "summary",
    "summary.chars",
    "summary.cost",
    "summary.cost[].amount",
    "summary.cost[].currency",
    "summary.dictations",
    "summary.saved_ms",
    "summary.spoken_ms",
    "summary.words",
];
