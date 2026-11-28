//! 기록 화면의 검색·거르기와 「주의 필요」 셈(storage.md 「수정을 어떻게 수집하나」, D-68 「기록」).
//!
//! 검색어는 받아쓴 내용과 같이 [`SensitiveText`] 로 받고 이 모듈 밖으로 내보내지 않는다(로그·오류에 싣지 않는다).

use crate::error::Result;
use crate::records::Utterance;
use crate::store::{Store, utterance_from_row};
use crate::types::{SensitiveText, UnixMillis, UtteranceStatus};

/// 「주의 필요」를 세는 기간: 지금부터 168시간(D-68 「기록」의 「최근 7일」).
pub const ATTENTION_WINDOW_MS: i64 = 168 * 60 * 60 * 1000;

/// 「주의 필요」인 상태. 사용자가 결과를 받았는지 확인하지 못했거나 받지 못한 발화다.
pub const ATTENTION_STATUSES: [UtteranceStatus; 4] = [
    UtteranceStatus::ClipboardOnly,
    UtteranceStatus::InsertUnconfirmed,
    UtteranceStatus::InsertFailed,
    UtteranceStatus::Failed,
];

/// 필터 칩.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryShow {
    #[default]
    All,
    /// 「주의 필요」(아래 [`Store::attention_count`] 와 같은 조건).
    Attention,
    /// 「고친 것」: 살아 있는 수정이 있다(목록 줄의 「고침」과 같은 판정, 미리보기 수정 포함).
    Corrected,
}

/// 앱·프로필 드롭다운 하나.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum KeyFilter {
    /// 거르지 않는다.
    #[default]
    Any,
    /// 그 열이 비어 있는 발화만.
    Missing,
    /// 그 값과 정확히 같은 발화만.
    Is(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryQuery {
    /// 보이는 결과(가장 최근 수정, 없으면 `final_text`, 없으면 `replaced_text`)에 이 글이 들어 있는 발화. 빈 글은 거르지
    /// 않는다. `%`·`_` 도 글자 그대로 찾는다. 대소문자는 ASCII 만 가리지 않는다(SQLite `LIKE`).
    pub search: Option<SensitiveText>,
    pub show: HistoryShow,
    pub app: KeyFilter,
    pub profile: KeyFilter,
    pub limit: u32,
}

/// 드롭다운에 올릴 값: 톰스톤 아닌 발화에 있는 서로 다른 앱·프로필(`None` 은 빈 칸). 정렬은 SQLite 기본(바이트) 순.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryKeys {
    pub apps: Vec<Option<String>>,
    pub profiles: Vec<Option<String>>,
}

/// 「주의 필요」 기간의 시작(포함).
pub fn attention_since(now: UnixMillis) -> UnixMillis {
    UnixMillis(now.0 - ATTENTION_WINDOW_MS)
}

/// 「주의 필요」 조건. `?since` 는 기간 시작(포함). 상태 이름은 [`ATTENTION_STATUSES`] 와 같아야 한다(시험이 지킨다).
const ATTENTION_WHERE: &str = "u.created_at >= :since \
    AND u.status IN ('clipboard_only', 'insert_unconfirmed', 'insert_failed', 'failed')";

/// 목록이 보이는 결과. `history.rs`(앱)의 `item` 과 같은 순서다.
const SHOWN_TEXT: &str = "COALESCE((SELECT c.corrected_text FROM correction c \
    WHERE c.utterance_id = u.id AND c.deleted_at IS NULL \
    ORDER BY c.created_at DESC, c.id DESC LIMIT 1), u.final_text, u.replaced_text)";

/// `LIKE` 의 `%`·`_` 와 이스케이프 글자를 글자 그대로 찾게 바꾼다.
fn like_pattern(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('%');
    for ch in text.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

/// 드롭다운 하나를 SQL 매개변수 둘로: 방식(0 거르지 않음, 1 빈 칸, 2 같은 값)과 값.
fn key_params(filter: &KeyFilter) -> (i64, Option<&str>) {
    match filter {
        KeyFilter::Any => (0, None),
        KeyFilter::Missing => (1, None),
        KeyFilter::Is(value) => (2, Some(value.as_str())),
    }
}

impl Store {
    /// 기록 화면 목록. 새것부터, 톰스톤 제외. `now` 는 「주의 필요」 기간을 잰다.
    ///
    /// 검색은 `LIKE` 로 보이는 결과를 훑는다(FTS5 를 두지 않은 근거와 잰 값은 storage.md 「운영」).
    pub fn history_utterances(
        &self,
        query: &HistoryQuery,
        now: UnixMillis,
    ) -> Result<Vec<Utterance>> {
        let sql = format!(
            "SELECT u.* FROM utterance u \
             WHERE u.deleted_at IS NULL \
               AND (:app_kind = 0 OR (:app_kind = 1 AND u.app_id IS NULL) OR (:app_kind = 2 AND u.app_id = :app)) \
               AND (:profile_kind = 0 OR (:profile_kind = 1 AND u.profile_id IS NULL) \
                    OR (:profile_kind = 2 AND u.profile_id = :profile)) \
               AND (:show = 0 OR (:show = 1 AND {ATTENTION_WHERE}) \
                    OR (:show = 2 AND EXISTS (SELECT 1 FROM correction c \
                        WHERE c.utterance_id = u.id AND c.deleted_at IS NULL))) \
               AND (:pattern IS NULL OR {SHOWN_TEXT} LIKE :pattern ESCAPE '\\') \
             ORDER BY u.created_at DESC, u.id DESC LIMIT :limit"
        );
        let (app_kind, app) = key_params(&query.app);
        let (profile_kind, profile) = key_params(&query.profile);
        let show: i64 = match query.show {
            HistoryShow::All => 0,
            HistoryShow::Attention => 1,
            HistoryShow::Corrected => 2,
        };
        let pattern = query
            .search
            .as_ref()
            .filter(|s| !s.expose().is_empty())
            .map(|s| SensitiveText::new(like_pattern(s.expose())));
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(
            rusqlite::named_params! {
                ":app_kind": app_kind,
                ":app": app,
                ":profile_kind": profile_kind,
                ":profile": profile,
                ":show": show,
                ":since": attention_since(now),
                ":pattern": pattern,
                ":limit": query.limit,
            },
            utterance_from_row,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 내비 배지와 필터 칩의 「주의 필요」 수. 칩의 거르기([`HistoryShow::Attention`])와 같은 조건이다.
    pub fn attention_count(&self, now: UnixMillis) -> Result<u32> {
        let sql = format!(
            "SELECT COUNT(*) FROM utterance u WHERE u.deleted_at IS NULL AND {ATTENTION_WHERE}"
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        Ok(stmt.query_row(
            rusqlite::named_params! { ":since": attention_since(now) },
            |row| row.get(0),
        )?)
    }

    pub fn history_keys(&self) -> Result<HistoryKeys> {
        let column = |name: &str| -> Result<Vec<Option<String>>> {
            let sql = format!(
                "SELECT DISTINCT {name} FROM utterance WHERE deleted_at IS NULL ORDER BY {name}"
            );
            let mut stmt = self.conn.prepare_cached(&sql)?;
            let rows = stmt.query_map([], |row| row.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        Ok(HistoryKeys {
            apps: column("app_id")?,
            profiles: column("profile_id")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::params;

    use super::*;
    use crate::Device;
    use crate::records::{NewCorrection, NewUtterance, UtteranceFields};
    use crate::types::{CorrectionSource, UtteranceId};

    const NOW: i64 = 1_000_000_000_000;
    const HOUR: i64 = 60 * 60 * 1000;

    fn setup() -> (Store, Device) {
        let store = Store::open_in_memory().unwrap();
        let device = store.register_device("host").unwrap();
        (store, device)
    }

    /// 발화 하나를 `at` 에 쓴다. 저장소는 지금 시각으로 쓰므로 바로 고친다.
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

    fn with(status: UtteranceStatus, final_text: Option<&str>) -> UtteranceFields {
        let mut f = UtteranceFields::new(status);
        f.final_text = final_text.map(SensitiveText::new);
        f
    }

    fn correct(
        store: &Store,
        device: &Device,
        id: UtteranceId,
        text: &str,
        source: CorrectionSource,
    ) {
        store
            .add_correction(&NewCorrection {
                utterance_id: id,
                device_id: device.id,
                corrected_text: SensitiveText::new(text),
                source,
                edit_ops_json: None,
                use_as_example: false,
            })
            .unwrap();
    }

    fn ids(store: &Store, query: &HistoryQuery) -> Vec<UtteranceId> {
        store
            .history_utterances(query, UnixMillis(NOW))
            .unwrap()
            .iter()
            .map(|u| u.id)
            .collect()
    }

    fn search(text: &str) -> HistoryQuery {
        HistoryQuery {
            search: Some(SensitiveText::new(text)),
            limit: 100,
            ..HistoryQuery::default()
        }
    }

    #[test]
    fn search_reads_the_shown_text() {
        let (store, device) = setup();
        let plain = put(
            &store,
            &device,
            NOW - 3,
            with(UtteranceStatus::Inserted, Some("PR 리뷰 부탁해요")),
        );
        // 고친 발화는 고친 결과로만 찾는다(목록이 보이는 글).
        let fixed = put(
            &store,
            &device,
            NOW - 2,
            with(UtteranceStatus::Inserted, Some("리뷰 전 원문")),
        );
        correct(
            &store,
            &device,
            fixed,
            "배포 끝났어요",
            CorrectionSource::HistoryEdit,
        );
        // 입력하지 못한 발화는 치환 후 텍스트로 찾는다.
        let mut failed = with(UtteranceStatus::Failed, None);
        failed.replaced_text = Some(SensitiveText::new("리뷰 남김"));
        let failed = put(&store, &device, NOW - 1, failed);
        assert_eq!(ids(&store, &search("리뷰")), vec![failed, plain]);
        assert_eq!(ids(&store, &search("배포")), vec![fixed]);
        assert!(
            ids(&store, &search("원문")).is_empty(),
            "고치기 전 글로는 찾지 않는다"
        );
        assert_eq!(
            ids(&store, &search("pr")),
            vec![plain],
            "ASCII 는 대소문자를 가리지 않는다"
        );
        // 수정을 지우면(톰스톤) 목록이 원래 결과로 돌아가므로 검색도 원래 결과로 찾는다.
        let undone = put(
            &store,
            &device,
            NOW,
            with(UtteranceStatus::Inserted, Some("되돌린 원문")),
        );
        let correction = store
            .add_correction(&NewCorrection {
                utterance_id: undone,
                device_id: device.id,
                corrected_text: SensitiveText::new("지운 수정"),
                source: CorrectionSource::HistoryEdit,
                edit_ops_json: None,
                use_as_example: false,
            })
            .unwrap();
        assert!(store.delete_correction(&correction.id).unwrap());
        assert_eq!(ids(&store, &search("되돌린")), vec![undone]);
        assert!(ids(&store, &search("지운 수정")).is_empty());
    }

    #[test]
    fn search_takes_wildcards_literally() {
        let (store, device) = setup();
        let percent = put(
            &store,
            &device,
            NOW - 2,
            with(UtteranceStatus::Inserted, Some("진행 50% 끝")),
        );
        let under = put(
            &store,
            &device,
            NOW - 1,
            with(UtteranceStatus::Inserted, Some("snake_case 로")),
        );
        put(
            &store,
            &device,
            NOW,
            with(UtteranceStatus::Inserted, Some("진행 50 끝 snakeXcase")),
        );
        assert_eq!(ids(&store, &search("50%")), vec![percent]);
        assert_eq!(ids(&store, &search("e_c")), vec![under]);
        assert!(ids(&store, &search("\\")).is_empty());
        let back = put(
            &store,
            &device,
            NOW + 1,
            with(UtteranceStatus::Inserted, Some("C:\\temp")),
        );
        assert_eq!(ids(&store, &search(":\\t")), vec![back]);
    }

    #[test]
    fn empty_search_does_not_filter() {
        let (store, device) = setup();
        let a = put(
            &store,
            &device,
            NOW - 1,
            with(UtteranceStatus::Inserted, Some("a")),
        );
        let b = put(&store, &device, NOW, with(UtteranceStatus::Cancelled, None));
        assert_eq!(ids(&store, &search("")), vec![b, a]);
    }

    #[test]
    fn chips_and_dropdowns_filter_together() {
        let (store, device) = setup();
        let app = |status, app: Option<&str>, profile: Option<&str>| {
            let mut f = with(status, Some("글"));
            f.app_id = app.map(Into::into);
            f.profile_id = profile.map(Into::into);
            f
        };
        let slack_chat = put(
            &store,
            &device,
            NOW - 6,
            app(
                UtteranceStatus::ClipboardOnly,
                Some("com.slack"),
                Some("chat"),
            ),
        );
        let slack_none = put(
            &store,
            &device,
            NOW - 5,
            app(UtteranceStatus::Failed, Some("com.slack"), None),
        );
        let mail_chat = put(
            &store,
            &device,
            NOW - 4,
            app(UtteranceStatus::Inserted, Some("com.mail"), Some("chat")),
        );
        correct(
            &store,
            &device,
            mail_chat,
            "고친 글",
            CorrectionSource::PreviewEdit,
        );
        let no_app = put(
            &store,
            &device,
            NOW - 3,
            app(UtteranceStatus::InsertUnconfirmed, None, Some("chat")),
        );
        let undone = put(
            &store,
            &device,
            NOW - 2,
            app(UtteranceStatus::Inserted, Some("com.slack"), Some("chat")),
        );
        correct(
            &store,
            &device,
            undone,
            "취소한 수정",
            CorrectionSource::HistoryEdit,
        );
        let only = store.latest_correction(&undone).unwrap().unwrap();
        assert!(store.delete_correction(&only.id).unwrap());

        let q = |show, app, profile| HistoryQuery {
            show,
            app,
            profile,
            limit: 100,
            ..HistoryQuery::default()
        };
        let slack = || KeyFilter::Is("com.slack".into());
        let chat = || KeyFilter::Is("chat".into());
        assert_eq!(
            ids(&store, &q(HistoryShow::All, slack(), KeyFilter::Any)),
            vec![undone, slack_none, slack_chat]
        );
        assert_eq!(
            ids(&store, &q(HistoryShow::All, slack(), KeyFilter::Missing)),
            vec![slack_none]
        );
        assert_eq!(
            ids(
                &store,
                &q(HistoryShow::All, KeyFilter::Missing, KeyFilter::Any)
            ),
            vec![no_app]
        );
        assert_eq!(
            ids(&store, &q(HistoryShow::Attention, KeyFilter::Any, chat())),
            vec![no_app, slack_chat]
        );
        assert_eq!(
            ids(
                &store,
                &q(HistoryShow::Corrected, KeyFilter::Any, KeyFilter::Any)
            ),
            vec![mail_chat],
            "지운 수정은 세지 않는다"
        );
        assert!(ids(&store, &q(HistoryShow::Corrected, slack(), KeyFilter::Any)).is_empty());
        let mut searched = q(HistoryShow::Attention, slack(), KeyFilter::Any);
        searched.search = Some(SensitiveText::new("글"));
        assert_eq!(ids(&store, &searched), vec![slack_none, slack_chat]);
    }

    #[test]
    fn attention_is_the_last_168_hours_of_three_statuses() {
        let (store, device) = setup();
        let edge = put(
            &store,
            &device,
            NOW - 168 * HOUR,
            with(UtteranceStatus::ClipboardOnly, Some("a")),
        );
        put(
            &store,
            &device,
            NOW - 168 * HOUR - 1,
            with(UtteranceStatus::Failed, None),
        );
        let unconfirmed = put(
            &store,
            &device,
            NOW - HOUR,
            with(UtteranceStatus::InsertUnconfirmed, Some("b")),
        );
        // Android 가 넣지 못했다고 알린 발화(D-78).
        let not_inserted = put(
            &store,
            &device,
            NOW - 2 * HOUR,
            with(UtteranceStatus::InsertFailed, Some("d")),
        );
        let failed = put(
            &store,
            &device,
            NOW - 1,
            with(UtteranceStatus::Failed, None),
        );
        for status in [
            UtteranceStatus::Inserted,
            UtteranceStatus::Cancelled,
            UtteranceStatus::Empty,
        ] {
            put(&store, &device, NOW - 2, with(status, None));
        }
        let gone = put(
            &store,
            &device,
            NOW - 3,
            with(UtteranceStatus::ClipboardOnly, Some("c")),
        );
        assert!(store.delete_utterance(&gone).unwrap());

        assert_eq!(store.attention_count(UnixMillis(NOW)).unwrap(), 4);
        let chip = HistoryQuery {
            show: HistoryShow::Attention,
            limit: 100,
            ..HistoryQuery::default()
        };
        assert_eq!(
            ids(&store, &chip),
            vec![failed, unconfirmed, not_inserted, edge],
            "칩과 배지가 같은 수"
        );
        // 시간이 지나면 저절로 빠진다.
        assert_eq!(store.attention_count(UnixMillis(NOW + 1)).unwrap(), 3);
        assert_eq!(
            attention_since(UnixMillis(NOW)),
            UnixMillis(NOW - 168 * HOUR)
        );
    }

    #[test]
    fn limit_keeps_the_newest() {
        let (store, device) = setup();
        let ids_in: Vec<UtteranceId> = (0..5)
            .map(|i| {
                put(
                    &store,
                    &device,
                    NOW + i,
                    with(UtteranceStatus::Inserted, Some("x")),
                )
            })
            .collect();
        let q = HistoryQuery {
            limit: 2,
            ..HistoryQuery::default()
        };
        assert_eq!(ids(&store, &q), vec![ids_in[4], ids_in[3]]);
    }

    #[test]
    fn keys_list_live_apps_and_profiles_once() {
        let (store, device) = setup();
        let mut a = with(UtteranceStatus::Inserted, None);
        a.app_id = Some("com.slack".into());
        a.profile_id = Some("chat".into());
        put(&store, &device, 1, a.clone());
        put(&store, &device, 2, a);
        put(&store, &device, 3, with(UtteranceStatus::Inserted, None));
        let mut gone = with(UtteranceStatus::Inserted, None);
        gone.app_id = Some("com.gone".into());
        gone.profile_id = Some("gone".into());
        let gone = put(&store, &device, 4, gone);
        assert!(store.delete_utterance(&gone).unwrap());
        assert_eq!(
            store.history_keys().unwrap(),
            HistoryKeys {
                apps: vec![None, Some("com.slack".into())],
                profiles: vec![None, Some("chat".into())],
            }
        );
    }

    #[test]
    fn attention_statuses_match_the_stored_names() {
        let names: Vec<&str> = ATTENTION_STATUSES
            .iter()
            .map(UtteranceStatus::as_str)
            .collect();
        assert_eq!(
            names,
            [
                "clipboard_only",
                "insert_unconfirmed",
                "insert_failed",
                "failed"
            ]
        );
    }

    /// 검색 방식(`LIKE` 대 FTS5)을 정한 측정(storage.md 「운영」). 파일 DB 에 발화 `n` 건(한국어·영어 섞인 40~80자, 10% 는
    /// 수정이 달림)을 넣고 `HISTORY_LIMIT`(화면 200줄)로 네 가지 질의를 5번씩 잰 평균을 찍는다. 다시 재려면:
    /// `cargo test -p talkloft-store --release history::tests::search_timing -- --ignored --nocapture`
    #[test]
    #[ignore = "측정용: release 로 몇 초(빌드 제외)"]
    fn search_timing() {
        const PHRASES: [&str; 12] = [
            "PR 리뷰 끝나면 main 에 rebase 하고 배포할게요.",
            "useEffect 의존성 배열에 read 를 넣어 주세요.",
            "내일 오전 회의는 Zoom 으로 바꿀게요.",
            "점심 먹고 바로 확인할게요.",
            "이 함수는 Sensitive 로 감싸서 로그에 안 남게 해 주세요.",
            "첨부한 문서 확인 부탁드립니다.",
            "CI 가 깨져서 cargo clippy 경고부터 고칠게요.",
            "Slack 스레드에 정리해서 올려 둘게요.",
            "테스트 개수 먼저 보고 통과로 적어 주세요.",
            "API 키는 보안 저장소에만 넣어요.",
            "그 이슈는 다음 스프린트로 넘길게요.",
            "로컬에서는 재현이 안 돼요.",
        ];
        for n in [10_000_u32, 50_000, 100_000] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(dir.path().join("history.db")).unwrap();
            let device = store.register_device("host").unwrap();
            store.conn.execute_batch("BEGIN").unwrap();
            for i in 0..n {
                let a = PHRASES[(i as usize * 7) % PHRASES.len()];
                let b = PHRASES[(i as usize * 5 + 3) % PHRASES.len()];
                let text = if i % 3 == 0 {
                    a.to_owned()
                } else {
                    format!("{a} {b}")
                };
                let mut f = with(UtteranceStatus::Inserted, Some(&text));
                f.app_id = Some(format!("com.app{}", i % 5));
                f.profile_id = Some(format!("p{}", i % 3));
                let id = put(&store, &device, i64::from(i) * 60_000, f);
                if i % 10 == 0 {
                    correct(
                        &store,
                        &device,
                        id,
                        &format!("{text} 고침"),
                        CorrectionSource::HistoryEdit,
                    );
                }
            }
            store.conn.execute_batch("COMMIT").unwrap();
            let now = UnixMillis(i64::from(n) * 60_000);
            let cases: [(&str, HistoryQuery); 4] = [
                (
                    "검색 없음",
                    HistoryQuery {
                        limit: 200,
                        ..HistoryQuery::default()
                    },
                ),
                (
                    "자주 맞는 말(배포)",
                    HistoryQuery {
                        limit: 200,
                        ..search("배포")
                    },
                ),
                (
                    "맞는 것 없음",
                    HistoryQuery {
                        limit: 200,
                        ..search("없는말")
                    },
                ),
                (
                    "고친 것 + 검색",
                    HistoryQuery {
                        limit: 200,
                        show: HistoryShow::Corrected,
                        ..search("확인")
                    },
                ),
            ];
            for (name, query) in cases {
                let runs = 5;
                let start = std::time::Instant::now();
                let mut rows = 0;
                for _ in 0..runs {
                    rows = store.history_utterances(&query, now).unwrap().len();
                }
                let avg = start.elapsed() / runs;
                println!("{n:>7}건 {name:<16} {rows:>3}줄 {avg:>10.2?}");
            }
            let start = std::time::Instant::now();
            store.attention_count(now).unwrap();
            println!("{n:>7}건 주의 필요 셈 {:>10.2?}", start.elapsed());
        }
    }
}
