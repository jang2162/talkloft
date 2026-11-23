//! 통계(D-18, stats-dashboard.md 「계산 방식」)가 읽는 발화 행. 합계·백분위·날짜 칸은 core `stats` 가 계산한다.
//!
//! SQL 은 기간(`created_at` 인덱스)·프로필·앱 거르기와 톰스톤 제외, 그리고 행마다 필요한 값만 고른다. 받아쓴 텍스트는
//! 이 모듈 밖으로 나가지 않는다 — `final_text` 는 글자·단어 수로만 바꿔 넘긴다.

use rusqlite::{Row, params};

use crate::error::Result;
use crate::store::{ReadOnlyStore, Store};
use crate::types::{OutputMode, SensitiveText, UnixMillis, UtteranceStatus};

/// 통계가 볼 발화를 고르는 조건. 기간은 `[since, until)` 이다(둘 다 UTC 밀리초, 없으면 열린 쪽).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatsQuery {
    pub since: Option<UnixMillis>,
    pub until: Option<UnixMillis>,
    /// 이 프로필의 발화만(`profile_id` 가 같은 것).
    pub profile: Option<String>,
    /// 이 앱의 발화만(`app_id` 가 같은 것).
    pub app: Option<String>,
}

/// 통계용 발화 한 줄. 받아쓴 텍스트는 없고 수만 있다. JSON 열(`guard_json` 등)은 수치·제공자 ID·규칙 `match` 만
/// 담지만 열의 타입을 따라 [`SensitiveText`] 로 둔다.
#[derive(Clone, Debug, PartialEq)]
pub struct StatsRow {
    pub created_at: UnixMillis,
    pub app_id: Option<String>,
    pub profile_id: Option<String>,
    pub status: UtteranceStatus,
    /// `final_text` 의 글자(유니코드 스칼라) 수. 없으면 0.
    pub final_chars: i64,
    /// `final_text` 를 공백으로 나눈 조각 수. 없으면 0.
    pub final_words: i64,
    pub audio_ms: Option<i64>,
    pub latency_ms: Option<i64>,
    pub stt_tail_ms: Option<i64>,
    pub llm_ms: Option<i64>,
    pub preview_ms: Option<i64>,
    pub preview_edit_count: Option<i64>,
    pub output_mode: Option<OutputMode>,
    pub llm_provider: Option<String>,
    pub llm_model: Option<String>,
    pub llm_skipped_reason: Option<String>,
    pub llm_input_tokens: Option<i64>,
    pub llm_output_tokens: Option<i64>,
    pub tone_shift: Option<String>,
    pub ending_changes: Option<i64>,
    pub guard_json: Option<SensitiveText>,
    pub llm_attempts_json: Option<SensitiveText>,
    /// 요청을 만든 제공자마다 실은 매개변수(playground.md). 예산으로 건너뛰었거나 요청을 만들지 않은 칸(키 없음)은
    /// 빠지고, 하나도 없으면 NULL 이다. 통계는 이것으로 LLM 요청을 실제로 보냈는지 가른다.
    pub llm_params_json: Option<String>,
    pub stt_params_json: Option<String>,
    pub dictionary_hits_json: Option<SensitiveText>,
    /// 살아 있는 사용자 수정(`history_edit`·`fix_last`)이 하나라도 있다. 미리보기 수정(`preview_edit`)은 세지 않는다
    /// — 그것은 `preview_edit_count` 가 센다.
    pub user_corrected: bool,
}

const STATS_SQL: &str = "\
SELECT u.created_at, u.app_id, u.profile_id, u.status, u.final_text, u.audio_ms, u.latency_ms, \
       u.stt_tail_ms, u.llm_ms, u.preview_ms, u.preview_edit_count, u.output_mode, u.llm_provider, \
       u.llm_model, u.llm_skipped_reason, u.llm_input_tokens, u.llm_output_tokens, u.tone_shift, \
       u.ending_changes, u.guard_json, u.llm_attempts_json, u.llm_params_json, u.stt_params_json, \
       u.dictionary_hits_json, \
       EXISTS (SELECT 1 FROM correction c WHERE c.utterance_id = u.id AND c.deleted_at IS NULL \
               AND c.source IN ('history_edit', 'fix_last')) AS user_corrected \
FROM utterance u \
WHERE u.deleted_at IS NULL \
  AND u.created_at >= ?1 AND u.created_at < ?2 \
  AND (?3 IS NULL OR u.profile_id = ?3) \
  AND (?4 IS NULL OR u.app_id = ?4) \
ORDER BY u.created_at, u.id";

/// 사전 화면의 규칙별 적용 횟수(config.md 「1단계 설정 화면」의 사전 화면)가 읽는 행. 맞은 규칙이 있는 발화만이다.
#[derive(Clone, Debug, PartialEq)]
pub struct DictionaryHitRow {
    /// 입력 성공인지는 core 가 통계와 같은 판정으로 가른다(`stats::delivered`).
    pub status: UtteranceStatus,
    /// 맞은 규칙의 `match`·`to` 목록. 열의 타입을 따라 [`SensitiveText`] 다.
    pub dictionary_hits_json: SensitiveText,
}

const DICTIONARY_HITS_SQL: &str = "\
SELECT u.status, u.dictionary_hits_json \
FROM utterance u \
WHERE u.deleted_at IS NULL \
  AND u.created_at >= ?1 AND u.created_at < ?2 \
  AND (?3 IS NULL OR u.profile_id = ?3) \
  AND (?4 IS NULL OR u.app_id = ?4) \
  AND u.dictionary_hits_json IS NOT NULL \
ORDER BY u.created_at, u.id";

impl Store {
    /// 조건에 맞는 톰스톤이 아닌 발화를 오래된 것부터.
    pub fn stats_rows(&self, query: &StatsQuery) -> Result<Vec<StatsRow>> {
        let mut stmt = self.conn.prepare_cached(STATS_SQL)?;
        // 열린 쪽은 끝값으로 채워 `created_at` 인덱스 범위 검색이 늘 쓰이게 한다(`?1 IS NULL OR …` 꼴은 인덱스를 놓친다).
        let since = query.since.map_or(i64::MIN, |t| t.0);
        let until = query.until.map_or(i64::MAX, |t| t.0);
        let rows = stmt.query_map(params![since, until, query.profile, query.app], stats_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 조건에 맞는 톰스톤이 아닌 발화 중 맞은 치환 규칙이 있는 것을 오래된 것부터. 사전 화면의 횟수만 셀 때 쓴다 — 통계
    /// 보고서 전체를 만들지 않고, 받아쓴 텍스트와 다른 열을 읽지 않는다.
    pub fn dictionary_hit_rows(&self, query: &StatsQuery) -> Result<Vec<DictionaryHitRow>> {
        let mut stmt = self.conn.prepare_cached(DICTIONARY_HITS_SQL)?;
        let since = query.since.map_or(i64::MIN, |t| t.0);
        let until = query.until.map_or(i64::MAX, |t| t.0);
        let rows = stmt.query_map(params![since, until, query.profile, query.app], |row| {
            Ok(DictionaryHitRow {
                status: row.get("status")?,
                dictionary_hits_json: row.get("dictionary_hits_json")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

impl ReadOnlyStore {
    pub fn stats_rows(&self, query: &StatsQuery) -> Result<Vec<StatsRow>> {
        self.0.stats_rows(query)
    }

    pub fn dictionary_hit_rows(&self, query: &StatsQuery) -> Result<Vec<DictionaryHitRow>> {
        self.0.dictionary_hit_rows(query)
    }
}

fn stats_row(row: &Row<'_>) -> rusqlite::Result<StatsRow> {
    let final_text: Option<SensitiveText> = row.get("final_text")?;
    let (final_chars, final_words) = final_text.as_ref().map_or((0, 0), |t| {
        let text = t.expose();
        (
            i64::try_from(text.chars().count()).unwrap_or(i64::MAX),
            i64::try_from(text.split_whitespace().count()).unwrap_or(i64::MAX),
        )
    });
    Ok(StatsRow {
        created_at: row.get("created_at")?,
        app_id: row.get("app_id")?,
        profile_id: row.get("profile_id")?,
        status: row.get("status")?,
        final_chars,
        final_words,
        audio_ms: row.get("audio_ms")?,
        latency_ms: row.get("latency_ms")?,
        stt_tail_ms: row.get("stt_tail_ms")?,
        llm_ms: row.get("llm_ms")?,
        preview_ms: row.get("preview_ms")?,
        preview_edit_count: row.get("preview_edit_count")?,
        output_mode: row.get("output_mode")?,
        llm_provider: row.get("llm_provider")?,
        llm_model: row.get("llm_model")?,
        llm_skipped_reason: row.get("llm_skipped_reason")?,
        llm_input_tokens: row.get("llm_input_tokens")?,
        llm_output_tokens: row.get("llm_output_tokens")?,
        tone_shift: row.get("tone_shift")?,
        ending_changes: row.get("ending_changes")?,
        guard_json: row.get("guard_json")?,
        llm_attempts_json: row.get("llm_attempts_json")?,
        llm_params_json: row.get("llm_params_json")?,
        stt_params_json: row.get("stt_params_json")?,
        dictionary_hits_json: row.get("dictionary_hits_json")?,
        user_corrected: row.get("user_corrected")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CorrectionSource, Device, NewCorrection, NewUtterance, UtteranceFields, UtteranceId,
    };

    fn setup() -> (Store, Device) {
        let store = Store::open_in_memory().unwrap();
        let device = store.register_device("host").unwrap();
        (store, device)
    }

    /// 발화 하나를 `at`(UTC 밀리초)에 쓴다. 저장소는 지금 시각으로 쓰므로 바로 고친다.
    fn put(store: &Store, device: &Device, at: i64, fields: UtteranceFields) -> UtteranceId {
        let id = UtteranceId::new();
        store
            .insert_utterance(&NewUtterance {
                id,
                device_id: device.id,
                fields,
            })
            .unwrap();
        store
            .conn
            .execute(
                "UPDATE utterance SET created_at = ?1 WHERE id = ?2",
                params![at, id],
            )
            .unwrap();
        id
    }

    fn inserted(text: &str) -> UtteranceFields {
        let mut f = UtteranceFields::new(UtteranceStatus::Inserted);
        f.final_text = Some(SensitiveText::new(text));
        f
    }

    fn correction(store: &Store, device: &Device, id: UtteranceId, source: CorrectionSource) {
        store
            .add_correction(&NewCorrection {
                utterance_id: id,
                device_id: device.id,
                corrected_text: SensitiveText::new("고친 것"),
                source,
                edit_ops_json: None,
                use_as_example: false,
            })
            .unwrap();
    }

    #[test]
    fn rows_skip_tombstones_and_keep_order() {
        let (store, device) = setup();
        let late = put(&store, &device, 2_000, inserted("둘"));
        let early = put(&store, &device, 1_000, inserted("하나"));
        let gone = put(&store, &device, 1_500, inserted("지움"));
        assert!(store.delete_utterance(&gone).unwrap());
        let rows = store.stats_rows(&StatsQuery::default()).unwrap();
        let times: Vec<i64> = rows.iter().map(|r| r.created_at.0).collect();
        assert_eq!(times, vec![1_000, 2_000]);
        let _ = (late, early);
    }

    #[test]
    fn rows_carry_the_sent_llm_params() {
        let (store, device) = setup();
        let mut sent = inserted("보냄");
        sent.llm_params_json = Some(r#"[{"provider":"p","params":{}}]"#.into());
        put(&store, &device, 1_000, sent);
        put(&store, &device, 2_000, inserted("안 보냄"));
        let rows = store.stats_rows(&StatsQuery::default()).unwrap();
        let params: Vec<Option<&str>> = rows.iter().map(|r| r.llm_params_json.as_deref()).collect();
        assert_eq!(
            params,
            vec![Some(r#"[{"provider":"p","params":{}}]"#), None]
        );
    }

    #[test]
    fn period_is_half_open_and_filters_apply() {
        let (store, device) = setup();
        let mut a = inserted("a");
        a.profile_id = Some("chat".into());
        a.app_id = Some("com.slack".into());
        put(&store, &device, 1_000, a.clone());
        put(&store, &device, 2_000, a.clone());
        let mut b = inserted("b");
        b.profile_id = Some("code".into());
        b.app_id = Some("com.slack".into());
        put(&store, &device, 1_500, b);
        let query = StatsQuery {
            since: Some(UnixMillis(1_000)),
            until: Some(UnixMillis(2_000)),
            ..StatsQuery::default()
        };
        let times: Vec<i64> = store
            .stats_rows(&query)
            .unwrap()
            .iter()
            .map(|r| r.created_at.0)
            .collect();
        assert_eq!(times, vec![1_000, 1_500], "since 포함, until 제외");
        let chat = StatsQuery {
            profile: Some("chat".into()),
            app: Some("com.slack".into()),
            ..StatsQuery::default()
        };
        assert_eq!(store.stats_rows(&chat).unwrap().len(), 2);
        let other_app = StatsQuery {
            app: Some("com.apple.Terminal".into()),
            ..StatsQuery::default()
        };
        assert!(store.stats_rows(&other_app).unwrap().is_empty());
    }

    #[test]
    fn text_becomes_counts() {
        let (store, device) = setup();
        put(&store, &device, 1, inserted("PR 리뷰  부탁해요\n고마워"));
        put(
            &store,
            &device,
            2,
            UtteranceFields::new(UtteranceStatus::Cancelled),
        );
        let rows = store.stats_rows(&StatsQuery::default()).unwrap();
        assert_eq!((rows[0].final_chars, rows[0].final_words), (15, 4));
        assert_eq!((rows[1].final_chars, rows[1].final_words), (0, 0));
    }

    #[test]
    fn only_live_user_corrections_count() {
        let (store, device) = setup();
        let history = put(&store, &device, 1, inserted("a"));
        correction(&store, &device, history, CorrectionSource::HistoryEdit);
        let fix = put(&store, &device, 2, inserted("b"));
        correction(&store, &device, fix, CorrectionSource::FixLast);
        let preview = put(&store, &device, 3, inserted("c"));
        correction(&store, &device, preview, CorrectionSource::PreviewEdit);
        let undone = put(&store, &device, 4, inserted("d"));
        correction(&store, &device, undone, CorrectionSource::HistoryEdit);
        let only = store.latest_correction(&undone).unwrap().unwrap();
        assert!(store.delete_correction(&only.id).unwrap());
        let corrected: Vec<bool> = store
            .stats_rows(&StatsQuery::default())
            .unwrap()
            .iter()
            .map(|r| r.user_corrected)
            .collect();
        assert_eq!(corrected, vec![true, true, false, false]);
    }

    #[test]
    fn recent_of_matches_app_and_profile_including_empty() {
        let (store, device) = setup();
        let mut slack = inserted("a");
        slack.app_id = Some("com.slack".into());
        slack.profile_id = Some("chat".into());
        let a = put(&store, &device, 1, slack.clone());
        let b = put(&store, &device, 2, slack.clone());
        let gone = put(&store, &device, 3, slack);
        assert!(store.delete_utterance(&gone).unwrap());
        let mut other = inserted("b");
        other.app_id = Some("com.slack".into());
        let none = put(&store, &device, 4, other);
        let ids: Vec<UtteranceId> = store
            .recent_utterances_of(Some("com.slack"), Some("chat"), 10)
            .unwrap()
            .iter()
            .map(|u| u.id)
            .collect();
        assert_eq!(ids, vec![b, a]);
        let ids: Vec<UtteranceId> = store
            .recent_utterances_of(Some("com.slack"), None, 10)
            .unwrap()
            .iter()
            .map(|u| u.id)
            .collect();
        assert_eq!(ids, vec![none], "프로필이 빈 발화만");
    }

    #[test]
    fn hit_rows_are_live_rows_in_the_period_that_have_hits() {
        let (store, device) = setup();
        let with_hits = |status: UtteranceStatus, hits: &str| {
            let mut f = UtteranceFields::new(status);
            f.dictionary_hits_json = Some(SensitiveText::new(hits));
            f
        };
        put(
            &store,
            &device,
            900,
            with_hits(UtteranceStatus::Inserted, "[1]"),
        );
        put(
            &store,
            &device,
            1_000,
            with_hits(UtteranceStatus::Inserted, "[2]"),
        );
        put(&store, &device, 1_100, inserted("맞은 규칙 없음"));
        put(
            &store,
            &device,
            1_200,
            with_hits(UtteranceStatus::Cancelled, "[3]"),
        );
        let gone = put(
            &store,
            &device,
            1_300,
            with_hits(UtteranceStatus::Inserted, "[4]"),
        );
        assert!(store.delete_utterance(&gone).unwrap());
        put(
            &store,
            &device,
            2_000,
            with_hits(UtteranceStatus::Inserted, "[5]"),
        );
        let query = StatsQuery {
            since: Some(UnixMillis(1_000)),
            until: Some(UnixMillis(2_000)),
            ..StatsQuery::default()
        };
        let rows = store.dictionary_hit_rows(&query).unwrap();
        let got: Vec<(UtteranceStatus, &str)> = rows
            .iter()
            .map(|r| (r.status, r.dictionary_hits_json.expose()))
            .collect();
        // 입력 성공 판정은 core 가 한다(통계와 같은 함수) — 여기는 취소된 발화도 넘긴다.
        assert_eq!(
            got,
            vec![
                (UtteranceStatus::Inserted, "[2]"),
                (UtteranceStatus::Cancelled, "[3]")
            ]
        );
    }

    #[test]
    fn debug_never_shows_text() {
        let (store, device) = setup();
        put(&store, &device, 1, inserted("비밀 문장"));
        let rows = store.stats_rows(&StatsQuery::default()).unwrap();
        assert!(!format!("{rows:?}").contains("비밀"));
    }
}
