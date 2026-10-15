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
