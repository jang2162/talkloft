//! D-79 의 서버 몫을 실제 HTTP 로: 키 판 올리기(같은 교체 다시 받기, 먼저 바꾼 기기와의 충돌), 옛 키 판 푸시 거절,
//! 다시 봉하기의 옛 행 지우기, 복구 초대(복구본이 없으면 초대를 쓰지 않고 거절), 복구본 꺼내기, 해제 뒤 키 교체 권고 수.
//! 새 주소도 sync-b 의 규칙(인증 전 본문 16 KiB, 해제한 토큰 즉시 거절)을 지킨다.

mod support;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use support::sync::*;
use talkloft_store::SettingsTable;
use talkloft_sync::{
    Clock, HoldReason, HttpTransport, OsRandom, Scope, SyncClient, SyncError, SyncKey, Transport,
    TransportError, parse_recovery_link, reset_for_new_key,
};
use talkloft_sync_proto::{
    ErrorCode, ErrorResponse, MAX_SMALL_BODY_BYTES, PROTOCOL_VERSION, PullRequest, RotateKey,
    WrappedKey, path,
};

const T0: i64 = 1_800_000_000_000;

fn wrapped(key_version: u32) -> WrappedKey {
    WrappedKey {
        format: 1,
        key_version,
        kdf: "argon2id".into(),
        memory_kib: 65536,
        iterations: 3,
        parallelism: 1,
        salt: "c2FsdA==".into(),
        nonce: "bm9uY2U=".into(),
        ciphertext: "Y3Q=".into(),
    }
}

fn two_devices(server: &TestServer, key: &SyncKey) -> (Device, Device) {
    let code = server.invite();
    let a = Device::join(
        "A",
        1,
        key,
        server,
        Join::Invite(&code),
        ManualClock::at(T0),
    );
    let token = a.link_token();
    let b = Device::join(
        "B",
        2,
        key,
        server,
        Join::Link(&token),
        ManualClock::at(T0 + 1),
    );
    (a, b)
}

async fn raw(server: &TestServer, path: &str, token: Option<&str>, body: &str) -> (u16, String) {
    let mut req = reqwest::Client::new()
        .post(format!("{}{path}", server.url))
        .header("content-type", "application/json")
        .body(body.to_owned());
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    match req.send().await {
        Ok(res) => (res.status().as_u16(), res.text().await.unwrap_or_default()),
        // 본문을 다 보내기 전에 서버가 답하고 닫으면 끊김으로 보인다(http.rs 「rejected_before_reading」). 거절로 센다.
        Err(_) => (0, String::new()),
    }
}

fn error_of(body: &str) -> ErrorCode {
    serde_json::from_str::<ErrorResponse>(body)
        .unwrap_or_else(|e| panic!("{e}: {body}"))
        .error
}

fn token_of(d: &Device) -> String {
    // 시험 기기의 전송이 든 토큰을 꺼낼 길이 없어, 같은 계정에 새 연결 토큰으로 붙은 기기를 하나 더 만든다.
    let link = d.link_token();
    d.rt.block_on(
        HttpTransport::new(d.transport.server_url())
            .unwrap()
            .connect_link(&link, "D9", "raw"),
    )
    .unwrap()
    .device_token
}

#[test]
fn key_rotation_over_http_reseals_rows_and_refuses_the_old_key() {
    let server = TestServer::start();
    let k1 = shared_key();
    let (mut a, mut b) = two_devices(&server, &k1);
    a.edit(|t| t.put_vocabulary_term("React", "V"));
    a.edit(|t| t.put_profile("work", "V", r#"{"v":1}"#));
    a.sync();
    b.sync();
    let old_rows: Vec<String> = server
        .rows(&a.account_id)
        .into_iter()
        .map(|r| r.envelope.row_id)
        .collect();
    assert_eq!(old_rows.len(), 2);

    let k2 = k1.next(&mut OsRandom).unwrap();
    a.rt.block_on(
        SyncClient::new(k1.derive(), a.id, OsRandom, a.clock.clone()).announce_rotation(
            &mut a.transport,
            &k2.derive(),
            None,
        ),
    )
    .unwrap();
    // 같은 교체를 다시 보내도 된다(끊긴 뒤 이어 하기). 다른 새 키로 같은 판을 보내면 충돌이다.
    a.rt.block_on(
        SyncClient::new(k1.derive(), a.id, OsRandom, a.clock.clone()).announce_rotation(
            &mut a.transport,
            &k2.derive(),
            None,
        ),
    )
    .unwrap();
    let other = k1.next(&mut OsRandom).unwrap();
    let err =
        b.rt.block_on(
            SyncClient::new(k1.derive(), b.id, OsRandom, b.clock.clone()).announce_rotation(
                &mut b.transport,
                &other.derive(),
                None,
            ),
        )
        .unwrap_err();
    assert!(
        matches!(err, SyncError::Transport(TransportError::KeyConflict)),
        "{err:?}"
    );

    // 옛 키 판의 푸시는 통째로 409 `stale_key`.
    b.edit(|t| t.put_vocabulary_term("Late", "V"));
    let err =
        b.rt.block_on(b.client.push(&mut b.store, &mut b.transport))
            .unwrap_err();
    assert!(
        matches!(err, SyncError::Transport(TransportError::StaleKey)),
        "{err:?}"
    );

    // A 가 다시 봉한다: 옛 행 이름은 서버에서 사라지고 모든 봉투가 2판이다.
    a.client =
        SyncClient::new(k2.derive(), a.id, OsRandom, a.clock.clone()).with_previous(k1.derive());
    let now = a.clock.now();
    reset_for_new_key(&mut a.store, a.id, now).unwrap();
    let report = a.sync();
    assert_eq!(report.resealed.map(|r| (r.resealed, r.left)), Some((2, 0)));
    let rows = server.rows(&a.account_id);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.envelope.key_version == 2));
    assert!(rows.iter().all(|r| !old_rows.contains(&r.envelope.row_id)));
    let mut synced = a.synced_rows();
    synced.sort_by(|x, y| (x.table, &x.key).cmp(&(y.table, &y.key)));
    assert_eq!(synced, server_rows(&server, &k2, &a.account_id));

    // 옛 키의 B 는 받지도 올리지도 않고 모든 몫을 보류한다.
    let report = b.sync();
    assert_eq!(
        report.pulls[0].held.get(&Scope::Dictionary),
        Some(&HoldReason::KeyVersion { found: 2, have: 1 })
    );
    assert_eq!(report.pushes[0].sent, 0);
    assert!(a.row(SettingsTable::VocabularyTerm, "Late").is_none());
}

#[test]
fn recovery_invites_are_refused_without_a_recovery_key_and_used_once() {
    let server = TestServer::start();
    let k1 = shared_key();
    let (a, _b) = two_devices(&server, &k1);
    let rt = runtime();
    let now = talkloft_sync_server::now_ms();
    let (_, code) = server
        .db
        .create_recovery_invite(&a.account_id, now, 3_600_000, "lost all")
        .unwrap();
    let link = format!("{}{}{code}", server.url, path::RECOVER_LINK_PREFIX);
    let (url, parsed) = parse_recovery_link(&link).unwrap();
    assert_eq!(
        (url.as_str(), parsed.as_str()),
        (server.url.as_str(), code.as_str())
    );
    let anonymous = HttpTransport::new(&url).unwrap();

    // 브라우저로 연 복구 링크는 안내만 보이고 초대를 쓰지 않는다.
    let page = rt.block_on(async { reqwest::get(&link).await.unwrap().text().await.unwrap() });
    assert!(page.contains("talkloft"), "{page}");

    // 복구본이 없으면 거절하고 초대는 쓰지 않는다.
    let err = rt
        .block_on(anonymous.connect_recover(&code, "R1", "New Mac"))
        .unwrap_err();
    assert!(matches!(err, TransportError::NoRecoveryKey), "{err:?}");
    assert!(
        server
            .db
            .invites()
            .unwrap()
            .iter()
            .filter(|i| i.recover_account_id.is_some())
            .all(|i| i.used_at.is_none())
    );

    // 복구 코드는 새 계정 초대로 쓰지 못하고, 새 계정 초대는 복구로 쓰지 못한다.
    assert!(matches!(
        rt.block_on(anonymous.connect_invite(&code, "R1", "New Mac")),
        Err(TransportError::InvalidCode)
    ));
    let invite = server.invite();
    assert!(matches!(
        rt.block_on(anonymous.connect_recover(&invite, "R1", "New Mac")),
        Err(TransportError::InvalidCode)
    ));

    // 지금 키 판이 아닌 복구본은 받지 않는다.
    assert!(matches!(
        a.rt.block_on(a.transport.put_recovery_key(&wrapped(2))),
        Err(TransportError::StaleKey)
    ));
    a.rt.block_on(a.transport.put_recovery_key(&wrapped(1)))
        .unwrap();
    let r = rt
        .block_on(anonymous.connect_recover(&code, "R1", "New Mac"))
        .unwrap();
    assert_eq!(r.account_id, a.account_id);
    assert!(matches!(
        rt.block_on(anonymous.connect_recover(&code, "R2", "Other")),
        Err(TransportError::InvalidCode)
    ));
    let mut recovered = anonymous.clone().with_device_token(r.device_token);
    let got = rt.block_on(recovered.recovery_key()).unwrap();
    assert_eq!((got.key_version, got.wrapped), (1, Some(wrapped(1))));

    // 키를 바꾸며 복구본을 주지 않으면 옛 복구본이 지워진다(옛 키를 감쌌다).
    let k2 = k1.next(&mut OsRandom).unwrap();
    let mut t = a.transport.clone();
    a.rt.block_on(t.rotate_key(RotateKey {
        protocol: PROTOCOL_VERSION,
        from_version: 1,
        to_version: 2,
        check: talkloft_sync::envelope::key_check(&k2.derive()),
        recovery: None,
    }))
    .unwrap();
    let got = rt.block_on(recovered.recovery_key()).unwrap();
    assert_eq!((got.key_version, got.wrapped), (2, None));
    assert!(!server.db.accounts().unwrap()[0].has_recovery_key);
    assert_eq!(server.db.accounts().unwrap()[0].key_version, 2);
}

#[test]
fn new_key_endpoints_refuse_revoked_tokens_and_large_unauthenticated_bodies() {
    let server = TestServer::start();
    let k1 = shared_key();
    let (a, b) = two_devices(&server, &k1);
    let rt = runtime();
    let b_token = token_of(&b);
    // B 의 토큰(같은 계정, D9)을 해제하면 새 주소들도 곧바로 401.
    a.rt.block_on(a.transport.revoke_device("D9")).unwrap();
    rt.block_on(async {
        for (p, body) in [
            (path::RECOVERY_KEY_GET, r#"{"protocol":1}"#.to_owned()),
            (
                path::KEY_ROTATE,
                r#"{"protocol":1,"from_version":1,"to_version":2,"check":"abc","recovery":null}"#
                    .to_owned(),
            ),
        ] {
            let (s, body) = raw(&server, p, Some(&b_token), &body).await;
            assert_eq!((s, error_of(&body)), (401, ErrorCode::Unauthorized), "{p}");
        }
        // 인증 없는 복구 연결 주소도 16 KiB 상한이다.
        let padding = "x".repeat(MAX_SMALL_BODY_BYTES + 1);
        let connect =
            format!(r#"{{"protocol":1,"code":"{padding}","device_id":"R1","device_name":"Mac"}}"#);
        let (s, body) = raw(&server, path::CONNECT_RECOVER, None, &connect).await;
        assert!(
            s == 0 || (s, error_of(&body)) == (413, ErrorCode::TooLarge),
            "{s} {body}"
        );
    });
    assert_eq!(server.db.accounts().unwrap()[0].key_version, 1);
}

#[test]
fn the_device_list_counts_devices_revoked_since_the_last_key_change() {
    let server = TestServer::start();
    let k1 = shared_key();
    let (a, b) = two_devices(&server, &k1);
    assert_eq!(
        a.rt.block_on(a.transport.devices())
            .unwrap()
            .revoked_since_key_change,
        0
    );
    a.rt.block_on(a.transport.revoke_device(&b.id.to_string()))
        .unwrap();
    assert_eq!(
        a.rt.block_on(a.transport.devices())
            .unwrap()
            .revoked_since_key_change,
        1
    );
    // 해제한 뒤 키를 바꾸면 권고가 사라진다.
    let k2 = k1.next(&mut OsRandom).unwrap();
    let mut t = a.transport.clone();
    a.rt.block_on(t.rotate_key(RotateKey {
        protocol: PROTOCOL_VERSION,
        from_version: 1,
        to_version: 2,
        check: talkloft_sync::envelope::key_check(&k2.derive()),
        recovery: None,
    }))
    .unwrap();
    assert_eq!(
        a.rt.block_on(a.transport.devices())
            .unwrap()
            .revoked_since_key_change,
        0
    );
    // 옛 키 판의 봉투를 고의로 보내면 409 `stale_key`.
    let envelope = talkloft_sync_proto::Envelope {
        row_id: "r".into(),
        collection: "profile".into(),
        key_version: 1,
        nonce: STANDARD.encode([7u8; 24]),
        ciphertext: STANDARD.encode([1u8; 16]),
    };
    let err =
        a.rt.block_on(t.push(talkloft_sync_proto::PushRequest {
            protocol: PROTOCOL_VERSION,
            rows: vec![talkloft_sync_proto::PushRow {
                base_seq: None,
                envelope,
                replaces: None,
            }],
        }))
        .unwrap_err();
    assert!(matches!(err, TransportError::StaleKey), "{err:?}");
    let page =
        a.rt.block_on(t.pull(PullRequest {
            protocol: PROTOCOL_VERSION,
            since: 0,
            limit: 10,
        }))
        .unwrap();
    assert_eq!(page.key_version, 2);
    assert!(page.rows.is_empty());
}

/// 리뷰 재현(F1)의 실제 HTTP 판: 교체 도중 새 키로 붙은 기기가 같은 행을 먼저 올리면, 다시 봉하기는 거절되지만 서버가
/// 옛 판 봉투를 지워 교체가 끝난다.
#[test]
fn a_rejected_reseal_of_a_row_already_on_the_new_key_still_removes_the_old_envelope() {
    let server = TestServer::start();
    let k1 = shared_key();
    let (mut a, mut b) = two_devices(&server, &k1);
    a.edit(|t| t.put_vocabulary_term("React", "V"));
    a.sync();
    b.sync();
    let k2 = k1.next(&mut OsRandom).unwrap();
    a.rt.block_on(
        SyncClient::new(k1.derive(), a.id, OsRandom, a.clock.clone()).announce_rotation(
            &mut a.transport,
            &k2.derive(),
            None,
        ),
    )
    .unwrap();
    let token = a.link_token();
    let mut c = Device::join(
        "C",
        3,
        &k2,
        &server,
        Join::Link(&token),
        ManualClock::at(T0 + 5_000),
    );
    c.edit(|t| t.put_vocabulary_term("React", "W"));
    c.sync();

    a.client =
        SyncClient::new(k2.derive(), a.id, OsRandom, a.clock.clone()).with_previous(k1.derive());
    let now = a.clock.now();
    reset_for_new_key(&mut a.store, a.id, now).unwrap();
    let report = a.sync();
    let resealed = report.resealed.unwrap();
    assert_eq!(
        (resealed.resealed, resealed.superseded, resealed.left),
        (0, 1, 0)
    );
    let rows = server.rows(&a.account_id);
    assert_eq!(rows.len(), 1);
    assert!(rows.iter().all(|r| r.envelope.key_version == 2));
}
