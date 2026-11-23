use talkloft_store::{NewUtterance, UtteranceFields, UtteranceStatus};

use super::*;

fn store() -> (Store, DeviceId) {
    let store = Store::open_in_memory().unwrap();
    let device = store.register_device("test").unwrap();
    (store, device.id)
}

fn insert(
    store: &Store,
    device: DeviceId,
    status: UtteranceStatus,
    final_text: Option<&str>,
) -> UtteranceId {
    let mut fields = UtteranceFields::new(status);
    fields.raw_text = Some("원문".into());
    fields.replaced_text = Some("치환".into());
    fields.final_text = final_text.map(SensitiveText::from);
    let id = UtteranceId::new();
    store
        .insert_utterance(&NewUtterance {
            id,
            device_id: device,
            fields,
        })
        .unwrap();
    id
}

#[test]
fn last_result_skips_cancelled_and_failed_utterances() {
    let (store, device) = store();
    let inserted = insert(&store, device, UtteranceStatus::Inserted, Some("결과"));
    insert(&store, device, UtteranceStatus::Cancelled, None);
    insert(&store, device, UtteranceStatus::Failed, None);
    let (id, text) = last_result(&store).unwrap().unwrap();
    assert_eq!(id, inserted);
    assert_eq!(text.expose(), "결과");
}

#[test]
fn last_result_prefers_the_latest_correction() {
    let (store, device) = store();
    let id = insert(&store, device, UtteranceStatus::ClipboardOnly, Some("결과"));
    save_correction(
        &store,
        device,
        &id.to_string(),
        "첫 수정",
        EditSource::HistoryEdit,
    )
    .unwrap();
    save_correction(
        &store,
        device,
        &id.to_string(),
        "둘째 수정",
        EditSource::FixLast,
    )
    .unwrap();
    assert_eq!(
        last_result(&store).unwrap().unwrap().1.expose(),
        "둘째 수정"
    );
}

#[test]
fn empty_history_has_no_last_result() {
    let (store, _) = store();
    assert!(last_result(&store).unwrap().is_none());
}

#[test]
fn list_and_detail_show_the_corrected_result() {
    let (store, device) = store();
    let id = insert(&store, device, UtteranceStatus::Inserted, Some("결과"));
    save_correction(
        &store,
        device,
        &id.to_string(),
        "고침",
        EditSource::HistoryEdit,
    )
    .unwrap();
    let items = recent(&store, 10).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].text.as_deref(), Some("고침"));
    assert!(items[0].corrected);
    assert_eq!(items[0].status, "inserted");

    let detail = detail(&store, &id.to_string()).unwrap().unwrap();
    assert_eq!(detail.raw_text.as_deref(), Some("원문"));
    assert_eq!(detail.replaced_text.as_deref(), Some("치환"));
    assert_eq!(detail.final_text.as_deref(), Some("결과"));
    assert_eq!(detail.corrected_text.as_deref(), Some("고침"));
    let correction = store.latest_correction(&id).unwrap().unwrap();
    assert_eq!(correction.source, CorrectionSource::HistoryEdit);
}

#[test]
fn list_falls_back_to_replaced_text_when_nothing_was_inserted() {
    let (store, device) = store();
    insert(&store, device, UtteranceStatus::Failed, None);
    assert_eq!(recent(&store, 10).unwrap()[0].text.as_deref(), Some("치환"));
}

#[test]
fn bad_corrections_are_refused() {
    let (store, device) = store();
    let id = insert(&store, device, UtteranceStatus::Inserted, Some("결과"));
    assert!(matches!(
        save_correction(
            &store,
            device,
            &id.to_string(),
            "  ",
            EditSource::HistoryEdit
        ),
        Err(HistoryError::EmptyText)
    ));
    assert!(matches!(
        save_correction(&store, device, "not-an-id", "x", EditSource::HistoryEdit),
        Err(HistoryError::BadId)
    ));
    assert!(matches!(
        save_correction(
            &store,
            device,
            &UtteranceId::new().to_string(),
            "x",
            EditSource::HistoryEdit
        ),
        Err(HistoryError::NotFound)
    ));
    assert!(store.latest_correction(&id).unwrap().is_none());
}

#[test]
fn saving_the_shown_result_unchanged_adds_no_correction() {
    let (store, device) = store();
    let id = insert(&store, device, UtteranceStatus::Inserted, Some("결과"));
    let save = |text: &str| {
        save_correction(
            &store,
            device,
            &id.to_string(),
            text,
            EditSource::HistoryEdit,
        )
        .unwrap()
    };
    // 편집 창을 열고 고치지 않고 저장했다.
    assert_eq!(save("결과"), None);
    assert!(store.latest_correction(&id).unwrap().is_none());
    assert!(
        !recent(&store, 1).unwrap()[0].corrected,
        "「고침」이 붙지 않는다"
    );

    let saved = save("고친 결과").expect("바뀌었으면 저장한다");
    // 지금 보이는 것은 그 수정이다. 같은 것을 다시 저장해도 한 줄뿐이다.
    assert_eq!(save("고친 결과"), None);
    assert_eq!(
        store
            .latest_correction(&id)
            .unwrap()
            .unwrap()
            .id
            .to_string(),
        saved
    );
    // 처음 결과로 되돌리는 것은 바뀐 것이다.
    assert!(save("결과").is_some());
}

#[test]
fn debug_output_hides_text() {
    let (store, device) = store();
    insert(&store, device, UtteranceStatus::Inserted, Some("비밀문장"));
    let items = recent(&store, 1).unwrap();
    assert!(!format!("{items:?}").contains("비밀문장"));
}

fn filter(
    search: &str,
    show: HistoryShowChoice,
    app: KeyChoice,
    profile: KeyChoice,
) -> HistoryFilter {
    HistoryFilter {
        search: search.into(),
        show,
        app,
        profile,
    }
}

#[test]
fn the_screen_filter_becomes_a_store_query() {
    let q = query_of(
        filter(
            "리뷰",
            HistoryShowChoice::Attention,
            KeyChoice::Is {
                value: "com.slack".into(),
            },
            KeyChoice::Missing,
        ),
        100,
    );
    assert_eq!(q.search.as_ref().map(SensitiveText::expose), Some("리뷰"));
    assert_eq!(q.show, HistoryShow::Attention);
    assert_eq!(q.app, KeyFilter::Is("com.slack".into()));
    assert_eq!(q.profile, KeyFilter::Missing);
    assert_eq!(q.limit, 100);
    let q = query_of(
        filter(
            "",
            HistoryShowChoice::Corrected,
            KeyChoice::Any,
            KeyChoice::Any,
        ),
        9_999,
    );
    assert_eq!(q.search, None, "빈 검색어는 찾지 않는다");
    assert_eq!(
        (q.show, q.app, q.profile),
        (HistoryShow::Corrected, KeyFilter::Any, KeyFilter::Any)
    );
    assert_eq!(q.limit, MAX_LIMIT);
}

#[test]
fn search_lists_items_like_the_plain_list() {
    let (store, device) = store();
    let hit = insert(
        &store,
        device,
        UtteranceStatus::ClipboardOnly,
        Some("배포 리뷰"),
    );
    insert(&store, device, UtteranceStatus::Inserted, Some("점심"));
    let items = search(
        &store,
        filter(
            "리뷰",
            HistoryShowChoice::All,
            KeyChoice::Any,
            KeyChoice::Any,
        ),
        100,
        UnixMillis::from_system_time(std::time::SystemTime::now()),
    )
    .unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, hit.to_string());
    assert_eq!(items[0].text.as_deref(), Some("배포 리뷰"));
}

#[test]
fn filter_debug_hides_the_search_text() {
    let f = filter(
        "비밀검색어",
        HistoryShowChoice::All,
        KeyChoice::Any,
        KeyChoice::Any,
    );
    assert!(!format!("{f:?}").contains("비밀검색어"));
}

#[test]
fn copy_reads_the_shown_result_in_the_list_order() {
    let (store, device) = store();
    let inserted = insert(&store, device, UtteranceStatus::Inserted, Some("결과"));
    assert_eq!(
        shown_text(&store, &inserted.to_string()).unwrap().expose(),
        "결과"
    );
    save_correction(
        &store,
        device,
        &inserted.to_string(),
        "고침",
        EditSource::HistoryEdit,
    )
    .unwrap();
    assert_eq!(
        shown_text(&store, &inserted.to_string()).unwrap().expose(),
        "고침",
        "가장 최근 수정이 먼저"
    );
    let failed = insert(&store, device, UtteranceStatus::Failed, None);
    assert_eq!(
        shown_text(&store, &failed.to_string()).unwrap().expose(),
        "치환",
        "입력하지 못한 발화는 치환 후 텍스트"
    );
    // 목록이 보이는 글과 복사하는 글이 같다.
    for item in recent(&store, 10).unwrap() {
        assert_eq!(
            item.text.as_deref(),
            Some(shown_text(&store, &item.id).unwrap().expose())
        );
    }
}

#[test]
fn copy_refuses_missing_deleted_and_textless_utterances() {
    let (store, device) = store();
    assert!(matches!(
        shown_text(&store, "not-an-id"),
        Err(HistoryError::BadId)
    ));
    assert!(matches!(
        shown_text(&store, &UtteranceId::new().to_string()),
        Err(HistoryError::NotFound)
    ));
    let gone = insert(&store, device, UtteranceStatus::Inserted, Some("지운 결과"));
    assert!(store.delete_utterance(&gone).unwrap());
    assert!(
        matches!(
            shown_text(&store, &gone.to_string()),
            Err(HistoryError::NotFound)
        ),
        "톰스톤은 복사하지 않는다"
    );
    let mut fields = UtteranceFields::new(UtteranceStatus::Empty);
    fields.raw_text = None;
    let empty = UtteranceId::new();
    store
        .insert_utterance(&NewUtterance {
            id: empty,
            device_id: device,
            fields,
        })
        .unwrap();
    assert!(matches!(
        shown_text(&store, &empty.to_string()),
        Err(HistoryError::NotFound)
    ));
}
