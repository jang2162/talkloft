//! D-71 작업 C 가 더한 클라이언트 동작: 되감긴 서버 알아보기(sync.md 「되감긴 서버」의 두 자리)와 첫 동기화의 합치기·
//! 바꾸기(D-71 「첫 동기화가 기기의 기존 값과 만날 때」). 기기마다 실제 설정 DB(임시 폴더), 서버는 메모리 서버다.

mod support;

use support::*;
use talkloft_store::SettingsTable;
use talkloft_sync::{
    AcceptAll, FirstSync, FirstSyncCounts, MemoryServer, Scope, SyncReport, pending,
};

const T0: i64 = 1_800_000_000_000;

fn devices(n: u8) -> (MemoryServer, Vec<Device>) {
    let server = MemoryServer::new();
    let key = shared_key();
    let names = ["A", "B", "C"];
    let devices = (0..n)
        .map(|i| {
            Device::new(
                names[i as usize],
                i + 1,
                &key,
                &server,
                ManualClock::at(T0 + i64::from(i)),
            )
        })
        .collect();
    (server, devices)
}

fn converged(server: &MemoryServer, devices: &[Device]) {
    let expected = server_rows(server, &shared_key());
    for d in devices {
        assert_eq!(sorted(d.synced_rows()), expected, "{}", d.name);
        assert!(pending(&d.store).unwrap().is_empty(), "{}", d.name);
    }
}

fn sync_all(devices: &mut [Device]) {
    for _ in 0..2 {
        for d in devices.iter_mut() {
            assert!(!d.sync().gave_up, "{}", d.name);
        }
    }
}

#[test]
fn a_device_that_only_pulls_notices_a_rewound_server_from_its_last_seq() {
    let (server, mut d) = devices(2);
    d[0].edit(|t| t.put_vocabulary_term("React", "V"));
    sync_all(&mut d);
    let backup = server.snapshot();

    d[0].edit(|t| t.put_vocabulary_term("Rust", "W"));
    d[0].edit(|t| t.put_vocabulary_term("Tauri", "X"));
    sync_all(&mut d);
    assert_eq!(d[1].store.sync_connection().unwrap().unwrap().pull_seq, 3);

    // 운영자가 백업으로 되돌렸다. B 는 아무것도 고치지 않았다 — 푸시 거절로는 알 수 없다.
    server.restore(&backup);
    let report = d[1].sync();
    assert!(report.rewound(), "{report:?}");
    assert!(report.pulls[0].rewound);
    assert!(!report.gave_up);
    // B 는 처음부터 받고 서버에 없던 두 행을 다시 올렸다.
    assert_eq!(server.rows().len(), 3);
    sync_all(&mut d);
    converged(&server, &d);
}

#[test]
fn a_rejection_with_an_older_sequence_reveals_a_rewound_server() {
    let (server, mut d) = devices(2);
    d[0].edit(|t| t.put_profile("work", "V", r#"{"v":1}"#));
    sync_all(&mut d);
    let backup = server.snapshot();
    d[0].clock.advance(1_000);
    d[0].edit(|t| t.put_profile("work", "V", r#"{"v":2}"#));
    assert!(!d[0].sync().gave_up);
    // 한 번 더 받아 자기가 올린 순번까지 받은 순번으로 둔다.
    assert!(!d[0].sync().gave_up);
    let a_seq = d[0].store.sync_connection().unwrap().unwrap().pull_seq;
    assert_eq!(a_seq, 2);

    // 되돌린 뒤 다른 기기가 먼저 올려 서버 순번이 A 가 받은 순번까지 다시 찼다. A 의 풀은 되감김을 모른다.
    server.restore(&backup);
    d[1].clock.advance(2_000);
    d[1].edit(|t| t.put_vocabulary_term("Kotlin", "V"));
    d[1].push();
    assert_eq!(server.last_seq(), a_seq);

    d[0].clock.advance(3_000);
    d[0].edit(|t| t.put_profile("work", "V", r#"{"v":3}"#));
    let report: SyncReport = d[0].sync();
    assert!(!report.pulls[0].rewound, "the pull alone cannot tell");
    assert!(report.pushes[0].rewound, "{report:?}");
    assert!(!report.gave_up, "{report:?}");
    // 처음부터 다시 받아 B 가 되돌린 뒤 올린 행을 놓치지 않았다.
    assert!(d[0].row(SettingsTable::VocabularyTerm, "Kotlin").is_some());
    sync_all(&mut d);
    converged(&server, &d);
    assert_eq!(
        d[1].row(SettingsTable::Profile, "work")
            .and_then(|r| r.body)
            .map(|b| b.into_inner())
            .as_deref(),
        Some(r#"{"v":3}"#)
    );
}

/// A 는 프로필 `p1`·`p2` 를 서버에 올렸다. B 는 연결 전부터 `p2`(더 나중에 고침)와 `p3` 을 갖고 있다.
fn second_device_with_its_own_profiles() -> (MemoryServer, Vec<Device>) {
    let (server, mut d) = devices(2);
    d[0].edit(|t| {
        t.put_profile("p1", "V", r#"{"from":"A"}"#)?;
        t.put_profile("p2", "W", r#"{"from":"A"}"#)
    });
    assert!(!d[0].sync().gave_up);
    d[1].clock.advance(10_000);
    d[1].edit(|t| {
        t.put_profile("p2", "W", r#"{"from":"B"}"#)?;
        t.put_profile("p3", "X", r#"{"from":"B"}"#)
    });
    (server, d)
}

#[test]
fn first_sync_preview_counts_what_each_choice_changes_without_writing() {
    let (_server, mut d) = second_device_with_its_own_profiles();
    let before = d[1].synced_rows();
    let b = &mut d[1];
    let preview = block_on(b.client.preview_first(&mut b.store, &mut b.transport)).unwrap();
    assert_eq!(preview.server_rows, 2);
    assert_eq!(
        preview.merge[&Scope::Profiles],
        FirstSyncCounts {
            from_server: 1,
            kept_local: 2,
            removed_local: 0
        }
    );
    assert_eq!(
        preview.replace[&Scope::Profiles],
        FirstSyncCounts {
            from_server: 2,
            kept_local: 0,
            removed_local: 1
        }
    );
    assert_eq!(d[1].synced_rows(), before, "preview writes nothing");
    assert_eq!(d[1].store.sync_connection().unwrap().unwrap().pull_seq, 0);
}

#[test]
fn first_sync_merge_keeps_the_later_local_values() {
    let (server, mut d) = second_device_with_its_own_profiles();
    let b = &mut d[1];
    let report = block_on(b.client.sync_first(
        &mut b.store,
        &mut b.transport,
        &mut AcceptAll,
        FirstSync::Merge,
    ))
    .unwrap();
    assert!(!report.gave_up);
    sync_all(&mut d);
    converged(&server, &d);
    let body = |d: &Device, key| {
        d.row(SettingsTable::Profile, key)
            .and_then(|r| r.body)
            .map(|b| b.into_inner())
    };
    assert_eq!(body(&d[0], "p2").as_deref(), Some(r#"{"from":"B"}"#));
    assert_eq!(body(&d[0], "p3").as_deref(), Some(r#"{"from":"B"}"#));
}

#[test]
fn first_sync_replace_takes_the_server_values_and_drops_local_only_items() {
    let (server, mut d) = second_device_with_its_own_profiles();
    let b = &mut d[1];
    let report = block_on(b.client.sync_first(
        &mut b.store,
        &mut b.transport,
        &mut AcceptAll,
        FirstSync::Replace,
    ))
    .unwrap();
    assert!(!report.gave_up);
    // p1·p2 를 서버 판으로, p3 을 지움.
    assert_eq!(report.pulls[0].applied.get(&Scope::Profiles), Some(&3));
    let live = |d: &Device, key| {
        d.row(SettingsTable::Profile, key)
            .filter(|r| r.deleted_at.is_none())
            .and_then(|r| r.body)
            .map(|b| b.into_inner())
    };
    assert_eq!(live(&d[1], "p2").as_deref(), Some(r#"{"from":"A"}"#));
    assert_eq!(live(&d[1], "p1").as_deref(), Some(r#"{"from":"A"}"#));
    assert_eq!(live(&d[1], "p3"), None, "local-only item is removed");
    sync_all(&mut d);
    converged(&server, &d);
    assert_eq!(live(&d[0], "p2").as_deref(), Some(r#"{"from":"A"}"#));
    assert_eq!(live(&d[0], "p3"), None);
}

/// D-76 B 의 이월: 서버에 `language` 문서가 없는데(다른 기기가 아직 2판이라 그 문서를 모른다) 「서버 값으로 바꾸기」를
/// 고르면 이 기기의 `language`(판 올림이 적은 `hide`)를 지우지 않는다. 미리보기도 지울 것으로 세지 않는다. 서버에
/// `language` 가 있으면 평소처럼 서버 값으로 바뀐다.
#[test]
fn first_sync_replace_keeps_this_devices_language_when_the_server_has_none() {
    let (server, mut d) = devices(2);
    d[0].edit(|t| t.put_vocabulary_term("React", "V"));
    assert!(!d[0].sync().gave_up);
    let hide = r#"{"hide":{"vocabulary":["talkloft"]}}"#;
    d[1].clock.advance(10_000);
    d[1].edit(|t| {
        t.put_document("language", hide)?;
        t.put_vocabulary_term("Local", "W")
    });
    let b = &mut d[1];
    let preview = block_on(b.client.preview_first(&mut b.store, &mut b.transport)).unwrap();
    assert_eq!(
        preview.replace[&Scope::Dictionary],
        FirstSyncCounts {
            from_server: 1,
            kept_local: 1,
            removed_local: 1
        },
        "only the local term is removed; the language row is kept"
    );
    let report = block_on(b.client.sync_first(
        &mut b.store,
        &mut b.transport,
        &mut AcceptAll,
        FirstSync::Replace,
    ))
    .unwrap();
    assert!(!report.gave_up);
    let live = |d: &Device, table, key| {
        d.row(table, key)
            .filter(|r| r.deleted_at.is_none())
            .and_then(|r| r.body.map(|b| b.into_inner()).or(Some(String::new())))
    };
    assert_eq!(
        live(&d[1], SettingsTable::Document, "language").as_deref(),
        Some(hide)
    );
    assert_eq!(live(&d[1], SettingsTable::VocabularyTerm, "Local"), None);
    sync_all(&mut d);
    converged(&server, &d);
    assert_eq!(
        live(&d[0], SettingsTable::Document, "language").as_deref(),
        Some(hide),
        "the kept language row went up to the server"
    );

    // 서버에 `language` 가 생긴 뒤 새로 붙는 기기의 바꾸기는 서버 값을 얹는다.
    let key = shared_key();
    let mut c = Device::new("C", 3, &key, &server, ManualClock::at(T0 + 50_000));
    c.edit(|t| t.put_document("language", r#"{"mixed":[]}"#));
    let report = block_on(c.client.sync_first(
        &mut c.store,
        &mut c.transport,
        &mut AcceptAll,
        FirstSync::Replace,
    ))
    .unwrap();
    assert!(!report.gave_up);
    assert_eq!(
        live(&c, SettingsTable::Document, "language").as_deref(),
        Some(hide)
    );
}

/// D-76 작업 C 가 넘긴 몫: 동기화를 켜기 전에 이 기기에서 받아쓰기 언어를 골라 그 `language` 행이 서버의 것(다른 기기의
/// 판 올림 `hide`)보다 나중이면, 합치기가 서버의 `hide` 를 진다 — 미리보기가 그것을 알린다. 서버 쪽에 `hide` 가 없거나 같으면
/// 알리지 않는다.
#[test]
fn first_sync_preview_flags_a_local_language_choice_that_would_drop_the_servers_hide() {
    for (server_body, local_body, at_risk) in [
        (
            r#"{"hide":{"vocabulary":["talkloft"]}}"#,
            r#"{"mixed":[]}"#,
            true,
        ),
        (
            r#"{"hide":{"vocabulary":["talkloft"]}}"#,
            r#"{"hide":{"vocabulary":["talkloft"]},"mixed":[]}"#,
            false,
        ),
        (r#"{"mixed":["en"]}"#, r#"{"mixed":[]}"#, false),
    ] {
        let (_server, mut d) = devices(2);
        d[0].edit(|t| t.put_document("language", server_body));
        assert!(!d[0].sync().gave_up);
        d[1].clock.advance(10_000);
        d[1].edit(|t| t.put_document("language", local_body));
        let b = &mut d[1];
        let preview = block_on(b.client.preview_first(&mut b.store, &mut b.transport)).unwrap();
        assert_eq!(
            preview.language_hide_at_risk, at_risk,
            "{server_body} / {local_body}"
        );
    }
    // 서버 쪽이 더 나중이면(합치기가 서버 값을 얹는다) 알리지 않는다.
    let (_server, mut d) = devices(2);
    d[1].edit(|t| t.put_document("language", r#"{"mixed":[]}"#));
    d[0].clock.advance(10_000);
    d[0].edit(|t| t.put_document("language", r#"{"hide":{"vocabulary":["talkloft"]}}"#));
    assert!(!d[0].sync().gave_up);
    let b = &mut d[1];
    let preview = block_on(b.client.preview_first(&mut b.store, &mut b.transport)).unwrap();
    assert!(!preview.language_hide_at_risk);
}
