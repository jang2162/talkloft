//! 동기화 한도(D-99)와, 한도를 정하지 않아도 늘 걸리는 보호. 실제 서버에 실제 클라이언트로 붙는다.

mod support;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use support::sync::*;
use talkloft_store::SettingsTable;
use talkloft_sync::{
    AccountLimit, Clock, HttpTransport, MemoryServer, OsRandom, SyncClient, SyncError, SyncKey,
    Transport, TransportError, reset_for_new_key,
};
use talkloft_sync_proto::{
    Envelope, MAX_CIPHERTEXT_CHARS, MAX_PUSH_BODY_BYTES, PROTOCOL_VERSION, PullRequest,
    PushRequest, PushRow, limit, path,
};
use talkloft_sync_server::db::{DB_FILE, LimitKind};

const T0: i64 = 1_800_000_000_000;

fn set(server: &TestServer, account: &str, kind: LimitKind, value: Option<u64>) {
    server.db.set_limits(account, &[(kind, value)]).unwrap();
}

fn device(server: &TestServer, key: &SyncKey, name: &'static str, n: u8, how: Join<'_>) -> Device {
    let clock = ManualClock::at(T0 + i64::from(n));
    Device::join(name, n, key, server, how, clock)
}

/// 기기 토큰 하나로 붙은 전송과 계정.
async fn joined(server: &TestServer) -> (HttpTransport, String, String) {
    let anonymous = HttpTransport::new(&server.url).unwrap();
    let joined = anonymous
        .connect_invite(&server.invite(), "D1", "Mac")
        .await
        .unwrap();
    let transport = anonymous.with_device_token(joined.device_token.clone());
    (transport, joined.account_id, joined.device_token)
}

fn row(row_id: &str, base_seq: Option<u64>, size: usize) -> PushRow {
    PushRow {
        base_seq,
        envelope: Envelope {
            row_id: row_id.to_owned(),
            collection: "profile".to_owned(),
            key_version: 1,
            nonce: STANDARD.encode([7u8; 24]),
            ciphertext: STANDARD.encode(vec![b'x'; size]),
        },
        replaces: None,
    }
}

async fn push<T: Transport>(t: &mut T, rows: Vec<PushRow>) -> Result<usize, TransportError> {
    let protocol = PROTOCOL_VERSION;
    let answer = t.push(PushRequest { protocol, rows }).await?;
    Ok(answer.accepted.len())
}

/// 상태와 두 머리말.
async fn answer(
    server: &TestServer,
    path: &str,
    token: Option<&str>,
    body: String,
) -> (u16, Option<String>, Option<u64>, serde_json::Value) {
    let mut request = reqwest::Client::new()
        .post(format!("{}{path}", server.url))
        .header("content-type", "application/json")
        .body(body);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.unwrap();
    let header = |name: &str| Some(response.headers().get(name)?.to_str().unwrap().to_owned());
    let (which, wait) = (header(limit::HEADER), header("retry-after"));
    let status = response.status().as_u16();
    let body = response.json().await.unwrap();
    (status, which, wait.map(|s| s.parse().unwrap()), body)
}

fn stored(server: &TestServer, account: &str) -> (i64, i64) {
    server
        .query(
            "SELECT storage_bytes, (SELECT COALESCE(sum(length(row_id) + length(nonce) + length(ciphertext)), 0)
               FROM envelope WHERE account_id = account.id)
             FROM account WHERE id = ?1",
            account,
        )
}

/// 저장 한도를 넘은 계정에서도 받기, 지우기, 키 교체와 다시 봉하기가 된다. 한도를 낮춰도 저장된 것은 남는다.
#[test]
fn a_full_account_can_still_pull_delete_and_change_its_key() {
    let server = TestServer::start();
    let k1 = shared_key();
    let mut a = device(&server, &k1, "A", 1, Join::Invite(&server.invite()));
    let link = a.link_token();
    let mut b = device(&server, &k1, "B", 2, Join::Link(&link));
    for term in ["React", "Rust", "Kotlin"] {
        a.edit(|t| t.put_vocabulary_term(term, "V"));
    }
    a.sync();
    set(&server, &a.account_id, LimitKind::StorageBytes, Some(1));
    assert_eq!(server.rows(&a.account_id).len(), 3);

    // 늘어나는 푸시는 통째로 거절되고, 그 전에 받은 다른 기기의 변경은 남는다.
    b.edit(|t| t.put_vocabulary_term("Late", "V"));
    let error = b.try_sync().unwrap_err();
    assert!(
        matches!(
            error,
            SyncError::Transport(TransportError::LimitExceeded(AccountLimit::Storage))
        ),
        "{error:?}"
    );
    assert!(b.row(SettingsTable::VocabularyTerm, "React").is_some());
    assert_eq!(server.rows(&a.account_id).len(), 3);

    a.clock.advance(1_000);
    a.edit(|t| t.delete_vocabulary_term("React"));
    assert_eq!(a.sync().pushes[0].accepted, 1);
    b.pull();
    let react = b.row(SettingsTable::VocabularyTerm, "React").unwrap();
    assert!(react.deleted_at.is_some());

    let now = a.clock.now();
    let k2 = k1.next(&mut OsRandom).unwrap();
    a.rt.block_on(
        SyncClient::new(k1.derive(), a.id, OsRandom, a.clock.clone()).announce_rotation(
            &mut a.transport,
            &k2.derive(),
            None,
        ),
    )
    .unwrap();
    a.client =
        SyncClient::new(k2.derive(), a.id, OsRandom, a.clock.clone()).with_previous(k1.derive());
    reset_for_new_key(&mut a.store, a.id, now).unwrap();
    let report = a.sync();
    assert_eq!(report.resealed.map(|r| (r.resealed, r.left)), Some((3, 0)));
    let rows = server.rows(&a.account_id);
    assert!(rows.len() == 3 && rows.iter().all(|r| r.envelope.key_version == 2));

    // 한도를 없애면 막혔던 것이 올라간다.
    set(&server, &a.account_id, LimitKind::StorageBytes, None);
    a.edit(|t| t.put_vocabulary_term("After", "V"));
    a.sync();
    assert_eq!(server.rows(&a.account_id).len(), 4);
}

/// 넘친 계정이 지운 항목의 내용을 비워 스스로 자리를 낸다. 실제 서버의 저장량이 줄고 새 변경이 올라간다.
#[test]
fn a_full_account_frees_the_space_of_deleted_items() {
    let server = TestServer::start();
    let key = shared_key();
    let mut a = device(&server, &key, "A", 1, Join::Invite(&server.invite()));
    let link = a.link_token();
    let mut b = device(&server, &key, "B", 2, Join::Link(&link));
    let body = |n: usize| format!(r#"{{"note":"{}"}}"#, "x".repeat(n));
    a.edit(|t| t.put_profile("old", "V", &body(3_000)));
    a.sync();
    a.clock.advance(1_000);
    a.edit(|t| t.delete_profile("old"));
    a.sync();
    b.sync();
    let (full, _) = stored(&server, &a.account_id);
    assert!(full > 3_000);
    set(
        &server,
        &a.account_id,
        LimitKind::StorageBytes,
        Some(full as u64),
    );
    b.edit(|t| t.put_profile("new", "W", &body(2_000)));
    b.sync();
    let (now, counted) = stored(&server, &a.account_id);
    assert_eq!(now, counted);
    assert!(now < full, "{now} {full}");
    a.sync();
    assert!(a.row(SettingsTable::Profile, "new").is_some());
}

/// 한도 둘레의 푸시에 메모리 서버와 실제 서버가 같은 답을 내고, 세어 둔 저장량이 실제 합과 같다.
#[test]
fn storage_rules_match_the_memory_server_and_the_stored_rows() {
    let server = TestServer::start();
    let rt = runtime();
    let (mut http, account, token) = rt.block_on(joined(&server));
    let memory = MemoryServer::new();
    let mut local = memory.transport();
    let mut seed = 0x5EED_u64;
    let mut next = move |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % n
    };
    let (mut taken, mut refused) = (0, 0);
    for step in 0..400 {
        if step % 50 == 0 {
            let limit = [None, Some(4_000), Some(2_000), Some(500)][next(4) as usize];
            memory.set_storage_limit(limit);
            set(
                &server,
                &account,
                LimitKind::StorageBytes,
                limit.map(|n| n as u64),
            );
        }
        let known = memory.rows();
        let rows: Vec<PushRow> = (0..=next(2))
            .map(|i| {
                let id = format!("r{}", (next(6) * 2) + i);
                let old = known.get(&id);
                // 작은 늘어남(지우기 표시)과 아무 크기를 섞는다.
                let size = match old {
                    Some((_, e)) if next(2) == 0 => e.ciphertext.len() / 4 * 3 + next(30) as usize,
                    _ => 16 + next(600) as usize,
                };
                row(&id, old.map(|(seq, _)| *seq), size)
            })
            .collect();
        let here = rt.block_on(push(&mut local, rows.clone())).ok();
        let there = rt.block_on(push(&mut http, rows)).ok();
        assert_eq!(here, there, "step {step}");
        match there {
            Some(_) => taken += 1,
            None => refused += 1,
        }
        let (counted, actual) = stored(&server, &account);
        assert_eq!(counted, actual, "step {step}");
    }
    assert!(taken > 50 && refused > 50, "{taken} {refused}");

    set(&server, &account, LimitKind::StorageBytes, Some(0));
    let body = serde_json::to_string(&PushRequest {
        protocol: PROTOCOL_VERSION,
        rows: vec![row("new", None, 100)],
    })
    .unwrap();
    let (status, which, _, body) = rt.block_on(answer(&server, path::PUSH, Some(&token), body));
    assert_eq!((status, which.as_deref()), (402, Some(limit::STORAGE)));
    assert_eq!(body["error"], "limit_exceeded");
    // 옛 앱은 모르는 칸이 있으면 본문을 읽지 못한다.
    assert_eq!(body.as_object().unwrap().len(), 3);
}

/// 지우기 표시의 몫을 되풀이해 저장량을 늘리지 못한다.
#[test]
fn a_full_account_cannot_keep_growing_little_by_little() {
    let server = TestServer::start();
    let rt = runtime();
    let (mut http, account, _) = rt.block_on(joined(&server));
    rt.block_on(push(
        &mut http,
        vec![row("a", None, 300), row("b", None, 300)],
    ))
    .unwrap();
    set(&server, &account, LimitKind::StorageBytes, Some(1));
    let before = stored(&server, &account).0;
    let mut seq = 1;
    for size in (315..).step_by(15) {
        if rt
            .block_on(push(&mut http, vec![row("a", Some(seq), size)]))
            .is_err()
        {
            break;
        }
        seq = server.db.accounts().unwrap()[0].last_seq;
    }
    let grown = stored(&server, &account).0 - before;
    assert!((1..=128).contains(&grown), "{grown}");
}

#[test]
fn a_new_device_is_refused_at_the_limit_and_its_code_still_works_later() {
    let server = TestServer::start();
    let a = device(
        &server,
        &shared_key(),
        "A",
        1,
        Join::Invite(&server.invite()),
    );
    let rt = runtime();
    let anonymous = HttpTransport::new(&server.url).unwrap();
    set(&server, &a.account_id, LimitKind::Devices, Some(1));
    let link = a.link_token();
    let connect = |id: &str| {
        serde_json::json!({ "protocol": 1, "code": link, "device_id": id, "device_name": "Mac" })
            .to_string()
    };
    let (status, which, _, body) =
        rt.block_on(answer(&server, path::CONNECT_LINK, None, connect("D2")));
    assert_eq!((status, which.as_deref()), (402, Some(limit::DEVICES)));
    assert_eq!(body["error"], "limit_exceeded");

    let refused = rt.block_on(anonymous.connect_link(&link, "D2", "Mac"));
    assert!(matches!(
        refused,
        Err(TransportError::LimitExceeded(AccountLimit::Devices))
    ));

    // 이미 붙은 기기가 다시 붙는 것은 새 기기가 아니다.
    let again = a.link_token();
    rt.block_on(anonymous.connect_link(&again, &device_id(1).to_string(), "A"))
        .unwrap();
    // 앞에서 거절된 코드는 쓰이지 않았다.
    set(&server, &a.account_id, LimitKind::Devices, Some(2));
    rt.block_on(anonymous.connect_link(&link, "D2", "Mac"))
        .unwrap();
}

#[test]
fn too_many_requests_are_told_when_to_come_back() {
    let server = TestServer::start();
    let rt = runtime();
    let (mut http, account, token) = rt.block_on(joined(&server));
    set(&server, &account, LimitKind::RequestsPerMinute, Some(3));
    for _ in 0..3 {
        rt.block_on(http.devices()).unwrap();
    }
    let body = r#"{"protocol":1}"#.to_owned();
    let (status, which, wait, body) =
        rt.block_on(answer(&server, path::DEVICES, Some(&token), body));
    assert_eq!((status, which.as_deref()), (429, Some(limit::REQUESTS)));
    assert!((1..=60).contains(&wait.unwrap()));
    assert_eq!(body["error"], "rate_limited");
    let refused = rt.block_on(http.devices());
    assert!(matches!(refused, Err(TransportError::RateLimited)));
    set(&server, &account, LimitKind::RequestsPerMinute, None);
    rt.block_on(push(&mut http, vec![row("a", None, 16)]))
        .unwrap();
}

// ---- 한도를 정하지 않아도 걸리는 보호 ----

/// 틀린 코드는 읽기만으로 거절한다. 다른 프로세스가 쓰는 동안에도 기다리지 않는다.
#[test]
fn a_wrong_code_is_refused_without_waiting_for_a_write() {
    let server = TestServer::start();
    let rt = runtime();
    let anonymous = HttpTransport::new(&server.url).unwrap();
    let mut other = rusqlite::Connection::open(server.data_dir().join(DB_FILE)).unwrap();
    let held = other
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let started = Instant::now();
    for _ in 0..3 {
        let refused = [
            rt.block_on(anonymous.connect_invite("wrong", "D1", "Mac")),
            rt.block_on(anonymous.connect_link("wrong", "D1", "Mac")),
            rt.block_on(anonymous.connect_recover("wrong", "D1", "Mac")),
        ];
        for answer in refused {
            assert!(matches!(answer, Err(TransportError::InvalidCode)));
        }
    }
    // 쓰기를 기다렸다면 요청마다 5초다.
    assert!(started.elapsed() < Duration::from_secs(15));
    drop(held);
    rt.block_on(anonymous.connect_invite(&server.invite(), "D1", "Mac"))
        .unwrap();
}

/// 큰 푸시는 차례로 받고, 그 동안에도 보통 푸시는 지나간다.
#[test]
fn ordinary_sync_goes_on_next_to_large_uploads() {
    let server = TestServer::start();
    let rt = runtime();
    let mut large = Vec::new();
    for _ in 0..4 {
        let (_, _, token) = rt.block_on(joined(&server));
        let mut stream = TcpStream::connect(server.addr).unwrap();
        write!(
            stream,
            "POST {} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {MAX_PUSH_BODY_BYTES}\r\n\r\n{{",
            path::PUSH
        )
        .unwrap();
        large.push(stream);
    }
    std::thread::sleep(Duration::from_millis(200));
    // 큰 본문은 하나씩만 읽는다. 차례를 기다리는 쪽은 소켓이 차서 더 보내지 못한다.
    let part = vec![b' '; 32 * 1024 * 1024];
    let read = large.iter_mut().filter_map(|stream| {
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        stream.write_all(&part).ok()
    });
    assert_eq!(read.count(), 1);
    let (mut http, ..) = rt.block_on(joined(&server));
    let started = Instant::now();
    let rows = (0..500)
        .map(|i| row(&format!("r{i}"), None, 1_000))
        .collect();
    assert_eq!(rt.block_on(push(&mut http, rows)).unwrap(), 500);
    assert!(started.elapsed() < Duration::from_secs(15));

    // 상한을 넘는다고 알린 본문은 읽지 않고 거절한다.
    let (_, _, token) = rt.block_on(joined(&server));
    let mut stream = TcpStream::connect(server.addr).unwrap();
    write!(
        stream,
        "POST {} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n",
        path::PUSH,
        MAX_PUSH_BODY_BYTES + 1
    )
    .unwrap();
    let mut head = [0; 12];
    stream.read_exact(&mut head).unwrap();
    assert_eq!(&head, b"HTTP/1.1 413");
}

/// 아주 큰 봉투가 많으면 쪽이 작아질 뿐 빠지는 행은 없다. 클라이언트는 `has_more` 로 이어 받는다.
#[test]
fn a_page_of_very_large_rows_is_split() {
    let server = TestServer::start();
    let rt = runtime();
    let (mut http, ..) = rt.block_on(joined(&server));
    let largest = MAX_CIPHERTEXT_CHARS / 4 * 3;
    for part in 0..4 {
        let rows = (0..25).map(|i| row(&format!("r{part}-{i}"), None, largest));
        rt.block_on(push(&mut http, rows.collect())).unwrap();
    }
    let (mut since, mut pages, mut seen) = (0, 0, 0);
    loop {
        let page = rt
            .block_on(http.pull(PullRequest {
                protocol: PROTOCOL_VERSION,
                since,
                limit: 500,
            }))
            .unwrap();
        pages += 1;
        seen += page.rows.len();
        assert!(page.rows.len() <= 64);
        since = page.rows.last().unwrap().seq;
        if !page.has_more {
            break;
        }
    }
    assert_eq!((pages, seen), (2, 100));
}
