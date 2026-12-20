//! 실제 HTTP 로 서버(`talkloft-sync-server`)와 클라이언트(`talkloft-sync`)를 맞물려 본다(D-71 작업 B). 서버는
//! 임시 데이터 폴더의 SQLite 로 루프백 임의 포트에서 듣는다.

mod support;

use std::sync::{Arc, Mutex};

use axum::Json;
use axum::extract::{Path, Request};
use axum::http::StatusCode;
use axum::http::header::{AUTHORIZATION, LOCATION};
use axum::routing::post;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use support::sync::*;
use talkloft_store::{SettingsTable, position_between};
use talkloft_sync::{
    HttpTransport, MemoryServer, SyncError, Transport, TransportError, parse_invite_link, pending,
};
use talkloft_sync_proto::{
    Accepted, Envelope, ErrorCode, ErrorResponse, PROTOCOL_VERSION, PullRequest, PullResponse,
    PulledRow, PushRequest, PushResponse, PushRow, WrappedKey, path,
};

const T0: i64 = 1_800_000_000_000;

fn envelope(row_id: &str, tag: &str) -> Envelope {
    Envelope {
        row_id: row_id.to_owned(),
        collection: "profile".to_owned(),
        key_version: 1,
        nonce: STANDARD.encode([7u8; 24]),
        ciphertext: STANDARD.encode(format!("{tag:-<16}")),
    }
}

fn push_row(row_id: &str, base: Option<u64>, tag: &str) -> PushRow {
    PushRow {
        base_seq: base,
        envelope: envelope(row_id, tag),
        replaces: None,
    }
}

// ---- 서버 규칙: 메모리 서버와 같은 답 ----

/// sync.md 「서버 규칙」을 한 전송에 차례로 묻고, 답을 글로 적는다. 메모리 서버와 실제 서버의 글이 같아야 한다.
async fn server_rules_transcript<T: Transport>(t: &mut T) -> Vec<String> {
    let mut out = Vec::new();
    let push = async |t: &mut T, rows: Vec<PushRow>| -> PushResponse {
        t.push(PushRequest {
            protocol: PROTOCOL_VERSION,
            rows,
        })
        .await
        .unwrap()
    };
    let r = push(
        t,
        vec![
            push_row("x", None, "x1"),
            push_row("y", None, "y1"),
            push_row("z", None, "z1"),
        ],
    )
    .await;
    out.push(format!("{:?} {:?}", r.accepted, r.rejected));
    // 같은 요청 안에서 따로 판정: x 는 옛 base(None) 로 거절, y 는 맞는 순번으로 받음, w 는 없는 행에 순번이라 거절.
    let r = push(
        t,
        vec![
            push_row("x", None, "x2"),
            push_row("y", Some(2), "y2"),
            push_row("w", Some(9), "w1"),
        ],
    )
    .await;
    out.push(format!("{:?} {:?}", r.accepted, r.rejected));
    for (since, limit) in [(0, 500), (0, 2), (2, 2), (3, 0), (4, 10)] {
        let page = t
            .pull(PullRequest {
                protocol: PROTOCOL_VERSION,
                since,
                limit,
            })
            .await
            .unwrap();
        let rows: Vec<_> = page
            .rows
            .iter()
            .map(|r| {
                (
                    r.seq,
                    r.envelope.row_id.clone(),
                    r.envelope.ciphertext.clone(),
                )
            })
            .collect();
        out.push(format!(
            "pull {since} {limit}: {rows:?} more={}",
            page.has_more
        ));
    }
    let err = t
        .pull(PullRequest {
            protocol: PROTOCOL_VERSION + 1,
            since: 0,
            limit: 1,
        })
        .await
        .unwrap_err();
    out.push(format!(
        "wrong protocol: {}",
        matches!(err, TransportError::ProtocolMismatch { server: 1, .. })
    ));
    out
}

#[test]
fn http_server_answers_the_server_rules_like_the_memory_server() {
    let memory = MemoryServer::new();
    let mut memory_transport = memory.transport();
    let rt = runtime();
    let expected = rt.block_on(server_rules_transcript(&mut memory_transport));

    let server = TestServer::start();
    let code = server.invite();
    let connected = rt
        .block_on(
            HttpTransport::new(&server.url)
                .unwrap()
                .connect_invite(&code, "D1", "Mac"),
        )
        .unwrap();
    let mut http = HttpTransport::new(&server.url)
        .unwrap()
        .with_device_token(connected.device_token);
    let got = rt.block_on(server_rules_transcript(&mut http));
    assert_eq!(got, expected);
    // 규칙 자체도 본다(두 구현이 함께 틀리지 않게).
    assert_eq!(
        got[1],
        r#"[Accepted { row_id: "y", seq: 4 }] [Rejected { row_id: "x", current_seq: Some(1) }, Rejected { row_id: "w", current_seq: None }]"#
    );
    assert!(got[2].starts_with("pull 0 500: [(1, \"x\""), "{}", got[2]);
    assert!(got[2].contains("(3, \"z\"") && got[2].contains("(4, \"y\""));
    assert!(
        !got[2].contains("(2, "),
        "overwritten seq 2 must not come back"
    );
    assert!(got[3].ends_with("more=true"));
    assert!(got[5].contains("(4, ") && got[5].ends_with("more=false"));
    assert_eq!(got.last().unwrap(), "wrong protocol: true");
}

// ---- 실제 클라이언트 세 기기 ----

struct World {
    server: TestServer,
    key: talkloft_sync::SyncKey,
    devices: Vec<Device>,
}

impl World {
    /// 초대로 A 가 계정을 만들고, A 가 만든 연결 토큰으로 B·C 가 붙는다.
    fn new() -> Self {
        let server = TestServer::start();
        let key = shared_key();
        let code = server.invite();
        let a = Device::join(
            "A",
            1,
            &key,
            &server,
            Join::Invite(&code),
            ManualClock::at(T0),
        );
        let b_token = a.link_token();
        let c_token = a.link_token();
        let b = Device::join(
            "B",
            2,
            &key,
            &server,
            Join::Link(&b_token),
            ManualClock::at(T0),
        );
        let c = Device::join(
            "C",
            3,
            &key,
            &server,
            Join::Link(&c_token),
            ManualClock::at(T0),
        );
        assert_eq!(a.account_id, b.account_id);
        assert_eq!(a.account_id, c.account_id);
        Self {
            server,
            key,
            devices: vec![a, b, c],
        }
    }

    fn sync_all(&mut self) {
        for _ in 0..2 {
            for d in &mut self.devices {
                assert!(!d.sync().gave_up, "{}", d.name);
            }
        }
    }

    fn tick(&mut self, ms: i64) {
        for d in &self.devices {
            d.clock.advance(ms);
        }
    }

    fn assert_converged(&self) {
        let server = server_rows(&self.server, &self.key, &self.devices[0].account_id);
        for d in &self.devices {
            assert_eq!(
                d.synced_rows(),
                server,
                "device {} differs from server",
                d.name
            );
            assert!(
                pending(&d.store).unwrap().is_empty(),
                "{} has pending rows",
                d.name
            );
        }
    }
}

fn body(d: &Device, table: SettingsTable, key: &str) -> Option<String> {
    d.row(table, key)
        .filter(|r| r.deleted_at.is_none())
        .and_then(|r| r.body.map(|b| b.into_inner()))
}

#[test]
fn three_devices_converge_through_the_real_server() {
    let mut w = World::new();
    // 같은 행 동시 수정: 나중 것이 이긴다.
    w.devices[0].edit(|t| t.put_profile("work", "V", r#"{"v":"A"}"#));
    w.sync_all();
    w.tick(1_000);
    w.devices[0].edit(|t| t.put_profile("work", "V", r#"{"v":"A2"}"#));
    w.tick(1_000);
    w.devices[1].edit(|t| t.put_profile("work", "V", r#"{"v":"B"}"#));
    w.devices[1].sync();
    let report = w.devices[0].sync();
    assert_eq!(
        report.pulls[0]
            .overwritten
            .get(&talkloft_sync::Scope::Profiles),
        Some(&1)
    );
    w.sync_all();
    for d in &w.devices {
        assert_eq!(
            body(d, SettingsTable::Profile, "work").as_deref(),
            Some(r#"{"v":"B"}"#)
        );
    }
    w.assert_converged();

    // 풀과 푸시 사이에 다른 기기가 끼어들면 그 행만 거절되고, 다음 동기화가 합친다.
    w.devices[0].edit(|t| t.put_vocabulary_term("React", "V"));
    w.sync_all();
    w.devices[0].edit(|t| t.put_vocabulary_term("React", "W"));
    w.tick(10);
    w.devices[1].edit(|t| t.put_vocabulary_term("React", "X"));
    w.devices[0].pull();
    w.devices[1].sync();
    let push = w.devices[0].push();
    assert_eq!((push.sent, push.accepted, push.rejected), (1, 0, 1));
    w.devices[0].sync();
    w.sync_all();
    assert_eq!(
        w.devices[0]
            .row(SettingsTable::VocabularyTerm, "React")
            .unwrap()
            .position
            .as_deref(),
        Some("X")
    );
    w.assert_converged();

    // 지우기 대 고치기: 나중에 다시 더한 쪽이 되살린다.
    w.tick(10);
    w.devices[2].edit(|t| t.delete_vocabulary_term("React"));
    w.devices[2].sync();
    w.tick(10);
    w.devices[1].edit(|t| t.put_vocabulary_term("React", "Y"));
    w.sync_all();
    for d in &w.devices {
        let row = d.row(SettingsTable::VocabularyTerm, "React").unwrap();
        assert!(row.deleted_at.is_none(), "{}", d.name);
        assert_eq!(row.position.as_deref(), Some("Y"));
    }
    w.assert_converged();
}

#[test]
fn random_edits_and_syncs_converge_through_the_real_server() {
    let mut w = World::new();
    let mut seed: u64 = 0x5EED;
    let mut next = move |n: u64| {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % n
    };
    let terms = ["React", "Vue", "Svelte", "Rust", "Tauri"];
    let positions = ["P", "Q", "R", "S"];
    for _ in 0..300 {
        let d = next(3) as usize;
        match next(6) {
            0 | 1 => {
                let term = terms[next(terms.len() as u64) as usize];
                let pos = positions[next(positions.len() as u64) as usize];
                w.devices[d].edit(|t| t.put_vocabulary_term(term, pos));
            }
            2 => {
                let term = terms[next(terms.len() as u64) as usize];
                w.devices[d].edit(|t| t.delete_vocabulary_term(term));
            }
            3 => {
                let v = next(1000);
                w.devices[d].edit(|t| t.put_profile("work", "V", &format!(r#"{{"v":{v}}}"#)));
            }
            4 => {
                w.devices[d].pull();
            }
            _ => {
                w.devices[d].sync();
            }
        }
        if next(4) == 0 {
            let ms = next(50) as i64;
            w.devices[d].clock.advance(ms);
        }
    }
    w.sync_all();
    w.assert_converged();
}

#[test]
fn pull_and_push_pages_over_http() {
    let server = TestServer::start();
    let key = shared_key();
    let code = server.invite();
    let mut a = Device::join(
        "A",
        1,
        &key,
        &server,
        Join::Invite(&code),
        ManualClock::at(T0),
    );
    let token = a.link_token();
    let mut b = Device::join(
        "B",
        2,
        &key,
        &server,
        Join::Link(&token),
        ManualClock::at(T0),
    );
    // 쪽 상한(500)을 두 번 넘는 행: 푸시도 풀도 여러 번에 나뉜다.
    a.edit(|t| {
        let mut prev: Option<String> = None;
        for i in 0..1_100 {
            let pos = position_between(prev.as_deref(), None).unwrap();
            t.put_vocabulary_term(&format!("term-{i:04}"), &pos)?;
            prev = Some(pos);
        }
        Ok(())
    });
    let report = a.sync();
    assert_eq!(report.pushes[0].sent, 1_100);
    assert_eq!(report.pushes[0].accepted, 1_100);
    let report = b.sync();
    assert_eq!(report.pulls[0].received, 1_100);
    assert_eq!(b.store.read_all().unwrap().vocabulary_terms.len(), 1_100);
    assert_eq!(server.rows(&a.account_id).len(), 1_100);
}

// ---- 연결과 기기 ----

#[test]
fn invite_link_device_list_revoke_and_recovery_key_over_http() {
    let server = TestServer::start();
    let rt = runtime();
    let code = server.invite();
    // 관리 명령이 찍는 링크 모양을 앱이 나눠 쓴다.
    let link = format!("{}{}{code}", server.url, path::INVITE_LINK_PREFIX);
    let (url, parsed) = parse_invite_link(&link).unwrap();
    assert_eq!(
        (url.as_str(), parsed.as_str()),
        (server.url.as_str(), code.as_str())
    );

    // 브라우저로 연 초대 링크는 안내만 보이고 초대를 쓰지 않는다.
    let page = rt
        .block_on(async { reqwest::get(&link).await.unwrap().text().await.unwrap() })
        .to_owned();
    assert!(page.contains("talkloft"), "{page}");

    let anonymous = HttpTransport::new(&url).unwrap();
    let a = rt
        .block_on(anonymous.connect_invite(&code, "D1", "Mac"))
        .unwrap();
    // 초대는 한 번.
    assert!(matches!(
        rt.block_on(anonymous.connect_invite(&code, "D9", "Other")),
        Err(TransportError::InvalidCode)
    ));
    let a_t = anonymous.clone().with_device_token(a.device_token.clone());
    let link_token = rt.block_on(a_t.create_link_token()).unwrap();
    let now = talkloft_sync_server::now_ms();
    let ttl = talkloft_sync_proto::LINK_TOKEN_TTL_MS;
    assert!((now..=now + ttl).contains(&link_token.expires_at));
    assert!(link_token.expires_at > now + ttl - 60_000);
    let b = rt
        .block_on(anonymous.connect_link(&link_token.link_token, "D2", "Phone"))
        .unwrap();
    assert_eq!(b.account_id, a.account_id);
    // 연결 토큰도 한 번.
    assert!(matches!(
        rt.block_on(anonymous.connect_link(&link_token.link_token, "D3", "Other")),
        Err(TransportError::InvalidCode)
    ));
    let mut b_t = anonymous.clone().with_device_token(b.device_token.clone());

    let devices = rt.block_on(b_t.devices()).unwrap().devices;
    let listed: Vec<_> = devices
        .iter()
        .map(|d| (d.device_id.as_str(), d.name.as_str(), d.this_device))
        .collect();
    assert_eq!(listed, [("D1", "Mac", false), ("D2", "Phone", true)]);

    let wrapped = WrappedKey {
        format: 1,
        key_version: 1,
        kdf: "argon2id".into(),
        memory_kib: 65536,
        iterations: 3,
        parallelism: 1,
        salt: "c2FsdA==".into(),
        nonce: "bm9uY2U=".into(),
        ciphertext: "Y3Q=".into(),
    };
    rt.block_on(a_t.put_recovery_key(&wrapped)).unwrap();
    assert_eq!(
        server.db.recovery_key(&a.account_id).unwrap(),
        Some(wrapped)
    );

    // A 가 B 를 해제하면 B 의 토큰은 곧바로 거절된다.
    rt.block_on(a_t.revoke_device("D2")).unwrap();
    let err = rt
        .block_on(b_t.pull(PullRequest {
            protocol: PROTOCOL_VERSION,
            since: 0,
            limit: 1,
        }))
        .unwrap_err();
    assert!(matches!(err, TransportError::Unauthorized), "{err:?}");
    assert!(matches!(
        rt.block_on(a_t.revoke_device("D2")),
        Err(TransportError::Server(m)) if m.contains("404")
    ));
    assert_eq!(rt.block_on(a_t.devices()).unwrap().devices.len(), 1);
}

#[test]
fn revoked_device_sync_fails_as_unauthorized() {
    let server = TestServer::start();
    let key = shared_key();
    let code = server.invite();
    let a = Device::join(
        "A",
        1,
        &key,
        &server,
        Join::Invite(&code),
        ManualClock::at(T0),
    );
    let token = a.link_token();
    let mut b = Device::join(
        "B",
        2,
        &key,
        &server,
        Join::Link(&token),
        ManualClock::at(T0),
    );
    b.sync();
    a.rt.block_on(a.transport.revoke_device(&b.id.to_string()))
        .unwrap();
    let err = b.try_sync().unwrap_err();
    assert!(
        matches!(err, SyncError::Transport(TransportError::Unauthorized)),
        "{err:?}"
    );
}

// ---- HTTP 겉면 ----

async fn raw(server: &TestServer, path: &str, token: Option<&str>, body: &str) -> (u16, String) {
    let mut req = reqwest::Client::new()
        .post(format!("{}{path}", server.url))
        .header("content-type", "application/json")
        .body(body.to_owned());
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let res = req.send().await.unwrap();
    (res.status().as_u16(), res.text().await.unwrap())
}

/// 서버가 본문을 다 읽기 전에 거절할 요청을 보낸다. 서버는 답(`status`·`code`)을 쓰고 남은 본문을 읽지 않은 채
/// 연결을 닫으므로, 클라이언트가 아직 본문을 보내는 중이면 커널이 RST 를 보내 답보다 연결 끊김(ECONNRESET·EPIPE)을
/// 먼저 보게 된다. 둘 다 「읽기 전에 거절됨」으로 인정한다. 서버가 본문을 받아들였는지는 부르는 쪽이 서버 상태로 본다.
async fn rejected_before_reading(
    server: &TestServer,
    path: &str,
    token: Option<&str>,
    body: &str,
    status: u16,
    code: ErrorCode,
) {
    let mut req = reqwest::Client::new()
        .post(format!("{}{path}", server.url))
        .header("content-type", "application/json")
        .body(body.to_owned());
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let answer = match req.send().await {
        Ok(res) => Ok((res.status().as_u16(), res.text().await)),
        Err(e) => Err(e),
    };
    match answer {
        Ok((s, Ok(b))) => assert_eq!((s, error_of(&b).error), (status, code), "{path}"),
        Ok((_, Err(e))) | Err(e) => assert!(connection_dropped(&e), "{path}: {e:?}"),
    }
}

/// 오류 사슬 어딘가에 상대가 연결을 끊었다는 입출력 오류가 있는지.
fn connection_dropped(e: &reqwest::Error) -> bool {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(err) = source {
        if let Some(io) = err.downcast_ref::<std::io::Error>()
            && matches!(
                io.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
            )
        {
            return true;
        }
        source = err.source();
    }
    false
}

fn error_of(body: &str) -> ErrorResponse {
    serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"))
}

#[test]
fn http_errors_have_a_status_and_a_json_body() {
    let server = TestServer::start();
    let rt = runtime();
    let code = server.invite();
    let token = rt
        .block_on(
            HttpTransport::new(&server.url)
                .unwrap()
                .connect_invite(&code, "D1", "Mac"),
        )
        .unwrap()
        .device_token;
    rt.block_on(async {
        let pull = r#"{"protocol":1,"since":0,"limit":10}"#;
        let (s, b) = raw(&server, path::PULL, None, pull).await;
        assert_eq!((s, error_of(&b).error), (401, ErrorCode::Unauthorized));
        let (s, b) = raw(&server, path::PULL, Some("not-a-token"), pull).await;
        assert_eq!((s, error_of(&b).error), (401, ErrorCode::Unauthorized));
        let (s, _) = raw(&server, path::PULL, Some(&token), pull).await;
        assert_eq!(s, 200);

        // 판이 다르면 모양이 달라도 판 오류.
        let (s, b) = raw(
            &server,
            path::PULL,
            Some(&token),
            r#"{"protocol":2,"whatever":true}"#,
        )
        .await;
        let e = error_of(&b);
        assert_eq!(
            (s, e.error, e.protocol),
            (400, ErrorCode::Protocol, PROTOCOL_VERSION)
        );

        // 모르는 칸: 오류 문구가 받은 값을 되읊지 않는다.
        let (s, b) = raw(
            &server,
            path::PULL,
            Some(&token),
            r#"{"protocol":1,"since":0,"limit":10,"secret-field-name":"secret-value"}"#,
        )
        .await;
        assert_eq!((s, error_of(&b).error), (400, ErrorCode::BadRequest));
        assert!(!b.contains("secret"), "{b}");

        // 겉모양이 틀린 봉투는 받아 두지 않는다(모든 기기의 그 몫이 보류되지 않게).
        let bad = |e: Envelope| {
            serde_json::to_string(&PushRequest {
                protocol: 1,
                rows: vec![PushRow {
                    base_seq: None,
                    envelope: e,
                    replaces: None,
                }],
            })
            .unwrap()
        };
        let good = envelope("x", "x");
        for broken in [
            Envelope {
                nonce: STANDARD.encode([1u8; 12]),
                ..good.clone()
            },
            Envelope {
                ciphertext: STANDARD.encode([1u8; 8]),
                ..good.clone()
            },
            Envelope {
                ciphertext: "not base64!".into(),
                ..good.clone()
            },
            Envelope {
                row_id: "has space".into(),
                ..good.clone()
            },
            Envelope {
                collection: "Profile".into(),
                ..good.clone()
            },
            Envelope {
                key_version: 0,
                ..good.clone()
            },
        ] {
            let (s, b) = raw(&server, path::PUSH, Some(&token), &bad(broken.clone())).await;
            assert_eq!(
                (s, error_of(&b).error),
                (400, ErrorCode::BadRequest),
                "{broken:?}"
            );
        }
        let long = Envelope {
            ciphertext: "A".repeat(talkloft_sync_proto::MAX_CIPHERTEXT_CHARS + 4),
            ..good.clone()
        };
        let (s, b) = raw(&server, path::PUSH, Some(&token), &bad(long)).await;
        assert_eq!((s, error_of(&b).error), (413, ErrorCode::TooLarge));
        let too_many = PushRequest {
            protocol: 1,
            rows: (0..501)
                .map(|i| push_row(&format!("r{i}"), None, "t"))
                .collect(),
        };
        let (s, b) = raw(
            &server,
            path::PUSH,
            Some(&token),
            &serde_json::to_string(&too_many).unwrap(),
        )
        .await;
        assert_eq!((s, error_of(&b).error), (413, ErrorCode::TooLarge));
        assert!(server.rows(&server.db.accounts().unwrap()[0].id).is_empty());

        // 기기 ID·이름 검사.
        let (s, b) = raw(
            &server,
            path::CONNECT_INVITE,
            None,
            r#"{"protocol":1,"code":"x","device_id":"not valid!","device_name":"Mac"}"#,
        )
        .await;
        assert_eq!((s, error_of(&b).error), (400, ErrorCode::BadRequest));
        let (s, b) = raw(
            &server,
            path::CONNECT_INVITE,
            None,
            r#"{"protocol":1,"code":"x","device_id":"D2","device_name":"Mac"}"#,
        )
        .await;
        assert_eq!((s, error_of(&b).error), (403, ErrorCode::InvalidCode));

        let (s, b) = raw(&server, "/v1/nope", None, "{}").await;
        assert_eq!((s, error_of(&b).error), (404, ErrorCode::NotFound));
        let health = reqwest::get(format!("{}{}", server.url, path::HEALTH))
            .await
            .unwrap();
        assert_eq!(health.status().as_u16(), 200);
    });
}

// ---- 틀리게 답하는 서버 ----

/// 서버가 보내지 않은 행 이름을 받았다고 답하면, 클라이언트는 그 행을 맞춘 것으로 적지 않는다 — 적으면 그 행의
/// 변경을 잃는다.
#[test]
fn accepted_row_ids_that_were_not_sent_are_not_recorded() {
    let real = TestServer::start();
    let key = shared_key();
    let code = real.invite();
    let mut a = Device::join(
        "A",
        1,
        &key,
        &real,
        Join::Invite(&code),
        ManualClock::at(T0),
    );

    let fake = TestServer::fake(axum::Router::new().route(
        path::PUSH,
        post(|Json(req): Json<PushRequest>| async move {
            Json(PushResponse {
                protocol: PROTOCOL_VERSION,
                accepted: req
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(i, _)| Accepted {
                        row_id: format!("never-sent-{i}"),
                        seq: 99 + i as u64,
                    })
                    .collect(),
                rejected: vec![],
            })
        }),
    ));
    a.transport = HttpTransport::new(&fake.url)
        .unwrap()
        .with_device_token("whatever");
    a.edit(|t| t.put_vocabulary_term("React", "V"));
    let report = a.push();
    assert_eq!((report.sent, report.accepted), (1, 1));
    assert_eq!(
        pending(&a.store).unwrap().len(),
        1,
        "the row must stay pending"
    );
    assert!(a.store.sync_rows().unwrap().is_empty());
}

/// 순번이 늘지 않는 쪽을 `has_more` 로 계속 주는 서버에 풀이 끝나지 않으면 안 된다. 멈추고 아무것도 적지 않는다.
#[test]
fn pull_stops_on_a_page_whose_sequence_does_not_increase() {
    let real = TestServer::start();
    let key = shared_key();
    let code = real.invite();
    let mut a = Device::join(
        "A",
        1,
        &key,
        &real,
        Join::Invite(&code),
        ManualClock::at(T0),
    );
    // 실제 서버에서 한 행을 받아 받은 순번을 1로 둔다(올린 행은 다음 풀에서 받는다).
    a.edit(|t| t.put_vocabulary_term("React", "V"));
    a.sync();
    a.sync();
    let before = a.store.sync_connection().unwrap().unwrap().pull_seq;
    assert_eq!(before, 1);

    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = calls.clone();
    let fake = TestServer::fake(axum::Router::new().route(
        path::PULL,
        post(move |Json(req): Json<PullRequest>| {
            let seen = seen.clone();
            async move {
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                // 늘 같은 순번(받은 순번 그대로)의 행 하나와 「더 있음」.
                Json(PullResponse {
                    protocol: PROTOCOL_VERSION,
                    rows: vec![PulledRow {
                        seq: req.since,
                        envelope: envelope("loop", "loop"),
                    }],
                    has_more: true,
                    last_seq: req.since,
                    key_version: 1,
                })
            }
        }),
    ));
    a.transport = HttpTransport::new(&fake.url)
        .unwrap()
        .with_device_token("whatever");
    let err = a.try_sync().unwrap_err();
    assert!(
        matches!(err, SyncError::Transport(TransportError::Server(_))),
        "{err:?}"
    );
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(a.store.sync_connection().unwrap().unwrap().pull_seq, before);
}

/// 서버 앞단(리버스 프록시)이 JSON 이 아닌 오류 쪽을 주면 상태만 알린다.
#[test]
fn non_json_error_pages_are_reported_by_status() {
    let fake = TestServer::fake(axum::Router::new().route(
        path::PULL,
        post(|| async {
            (
                axum::http::StatusCode::BAD_GATEWAY,
                "<html>bad gateway</html>",
            )
        }),
    ));
    let rt = runtime();
    let mut t = HttpTransport::new(&fake.url)
        .unwrap()
        .with_device_token("x");
    let err = rt
        .block_on(t.pull(PullRequest {
            protocol: PROTOCOL_VERSION,
            since: 0,
            limit: 1,
        }))
        .unwrap_err();
    assert!(
        matches!(&err, TransportError::Server(m) if m.contains("502")),
        "{err:?}"
    );
    // 서버가 꺼져 있으면 닿지 못한 것으로 알린다.
    let addr = fake.addr;
    drop(fake);
    let mut gone = HttpTransport::new(&format!("http://{addr}")).unwrap();
    let err = rt
        .block_on(gone.pull(PullRequest {
            protocol: PROTOCOL_VERSION,
            since: 0,
            limit: 1,
        }))
        .unwrap_err();
    assert!(matches!(err, TransportError::Unreachable(_)), "{err:?}");
}

/// 받은 요청을 메서드와 상관없이 모두 적는 자리. 301~303 을 따라가면 GET 으로 바뀌어 오므로 POST 만 세면 놓친다.
fn landing(seen: &Arc<Mutex<Vec<String>>>) -> axum::Router {
    let seen = seen.clone();
    axum::Router::new().fallback(async move |request: Request| {
        let (parts, body) = request.into_parts();
        let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        seen.lock().unwrap().push(format!(
            "{} {} token={} body={}",
            parts.method,
            parts.uri.path(),
            parts.headers.contains_key(AUTHORIZATION),
            !body.is_empty(),
        ));
    })
}

/// 서버나 그 앞단이 다른 주소로 넘겨도 따라가지 않는다. 따라가면 연결 코드·봉투·기기 토큰이 사용자가 설정하지 않은
/// 주소로 간다.
#[test]
fn redirects_are_reported_by_status_and_never_followed() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let elsewhere = TestServer::fake(landing(&seen));
    let other_origin = format!("{}/elsewhere", elsewhere.url);
    let redirect = |location: String| {
        post(async move |Path((status, _)): Path<(u16, String)>| {
            (
                StatusCode::from_u16(status).unwrap(),
                [(LOCATION, location)],
            )
        })
    };
    let front = TestServer::fake(
        landing(&seen)
            .route("/other-origin/{status}/{*path}", redirect(other_origin))
            .route(
                "/same-origin/{status}/{*path}",
                redirect("/elsewhere".to_owned()),
            ),
    );

    let rt = runtime();
    let mut problems = Vec::new();
    for to in ["other-origin", "same-origin"] {
        for status in [301, 302, 303, 307, 308] {
            let anonymous = HttpTransport::new(&format!("{}/{to}/{status}", front.url)).unwrap();
            let mut device = anonymous.clone().with_device_token("made-up-token");
            for request in ["invite", "link", "recover", "push", "pull"] {
                let err = rt.block_on(async {
                    match request {
                        "invite" => anonymous
                            .connect_invite("made-up-code", "D1", "Mac")
                            .await
                            .map(drop),
                        "link" => anonymous
                            .connect_link("made-up-code", "D1", "Mac")
                            .await
                            .map(drop),
                        "recover" => anonymous
                            .connect_recover("made-up-code", "D1", "Mac")
                            .await
                            .map(drop),
                        "push" => device
                            .push(PushRequest {
                                protocol: PROTOCOL_VERSION,
                                rows: vec![push_row("x", None, "x1")],
                            })
                            .await
                            .map(drop),
                        _ => device
                            .pull(PullRequest {
                                protocol: PROTOCOL_VERSION,
                                since: 0,
                                limit: 1,
                            })
                            .await
                            .map(drop),
                    }
                });
                let landed = std::mem::take(&mut *seen.lock().unwrap());
                let reported = matches!(
                    &err,
                    Err(TransportError::Server(m)) if m.starts_with(&format!("HTTP {status}"))
                );
                if !landed.is_empty() || !reported {
                    problems.push(format!("{to} {status} {request}: {landed:?} {err:?}"));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// 인증 없는 연결 주소는 작은 본문 상한이라, 누구나 큰 본문을 보내 서버 메모리를 채우지 못한다. 큰 상한은 인증된
/// 푸시에만 있고, 토큰이 틀린 푸시는 본문을 읽기 전에 401 이다.
#[test]
fn only_authenticated_pushes_may_send_large_bodies() {
    use talkloft_sync_proto::{MAX_PUSH_BODY_BYTES, MAX_SMALL_BODY_BYTES};
    let server = TestServer::start();
    let rt = runtime();
    let code = server.invite();
    let token = rt
        .block_on(
            HttpTransport::new(&server.url)
                .unwrap()
                .connect_invite(&code, "D1", "Mac"),
        )
        .unwrap()
        .device_token;
    // 상한을 넘는 큰 본문: 모양이 맞는 JSON 이라도 읽기 전에 막힌다.
    let padding = "x".repeat(MAX_SMALL_BODY_BYTES + 1);
    let connect =
        format!(r#"{{"protocol":1,"code":"{padding}","device_id":"D2","device_name":"Mac"}}"#);
    rt.block_on(async {
        for p in [path::CONNECT_INVITE, path::CONNECT_LINK] {
            rejected_before_reading(&server, p, None, &connect, 413, ErrorCode::TooLarge).await;
        }
        let pull = format!(r#"{{"protocol":1,"since":0,"limit":10,"pad":"{padding}"}}"#);
        rejected_before_reading(
            &server,
            path::PULL,
            Some(&token),
            &pull,
            413,
            ErrorCode::TooLarge,
        )
        .await;

        // 인증된 푸시는 작은 상한의 백 배가 넘는 본문도 받는다(500행 × 봉투 4 KiB).
        let big = PushRequest {
            protocol: 1,
            rows: (0..500)
                .map(|i| PushRow {
                    base_seq: None,
                    envelope: Envelope {
                        ciphertext: STANDARD.encode(vec![1u8; 3 * 1024]),
                        ..envelope(&format!("r{i}"), "t")
                    },
                    replaces: None,
                })
                .collect(),
        };
        let body = serde_json::to_string(&big).unwrap();
        assert!(body.len() > 100 * MAX_SMALL_BODY_BYTES && body.len() < MAX_PUSH_BODY_BYTES);
        // 틀린 토큰의 큰 푸시는 본문을 읽기 전에 401 이다. 2 MB 를 보내는 도중 연결이 끊길 수 있어 그것도 거절로
        // 인정하고, 아무것도 저장되지 않았다는 것은 서버 상태(빈 풀)로 본다. 뒤의 500행 푸시가 base 없이 모두
        // 받아들여지는 것도 같은 증거다.
        rejected_before_reading(
            &server,
            path::PUSH,
            Some("not-a-token"),
            &body,
            401,
            ErrorCode::Unauthorized,
        )
        .await;
        let empty = r#"{"protocol":1,"since":0,"limit":500}"#;
        let (s, b) = raw(&server, path::PULL, Some(&token), empty).await;
        assert_eq!(s, 200, "{b}");
        let pulled: PullResponse = serde_json::from_str(&b).unwrap();
        assert!(pulled.rows.is_empty(), "{pulled:?}");
        let (s, b) = raw(&server, path::PUSH, Some(&token), &body).await;
        assert_eq!(s, 200, "{b}");
        let accepted: PushResponse = serde_json::from_str(&b).unwrap();
        assert_eq!(accepted.accepted.len(), 500);
    });
}
