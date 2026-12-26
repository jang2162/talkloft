//! 사용량 기록(D-99): 이용량은 고객이 받은 것을 한 번, 원가는 업스트림을 부른 대로 센다. 쓰지 못해도 받아쓰기는 된다.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use support::relay::*;
use talkloft_relay::SessionSettings;
use talkloft_relay_proto::{Empty, path};
use talkloft_server::usage::today;
use talkloft_sync_server::db::{DB_FILE, TokenCounts, UpstreamCounts, UsageCounts, UsageRange};

fn range(by_device: bool) -> UsageRange<'static> {
    UsageRange {
        from: "0000-01-01",
        to: "9999-12-31",
        account: None,
        by_device,
    }
}

/// 한 계정의 이용량. 적힌 것이 없으면 모두 0이다.
fn used(relay: &TestRelay) -> UsageCounts {
    assert!(relay.usage.flush());
    let rows = relay.db.usage(&range(false)).unwrap();
    assert!(rows.len() <= 1, "{rows:?}");
    rows.first().map(|(_, counts)| *counts).unwrap_or_default()
}

/// 버려진 세션의 사용량. 세션은 목록에서 먼저 빠지고 사용량은 그 바로 뒤에 적히므로, 목록이 빈 것만 보고 읽으면 적히기 전일 수
/// 있다. 발화 수가 `utterances` 가 될 때까지 기다렸다 돌려준다. 끝내 되지 않으면 마지막 값을 돌려주어 견주는 쪽이 떨어진다.
async fn used_after_sweep(relay: &TestRelay, utterances: u64) -> UsageCounts {
    let started = Instant::now();
    loop {
        let counts = used(relay);
        if counts.utterances >= utterances || started.elapsed() > Duration::from_secs(5) {
            return counts;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// 업스트림 하나의 원가.
fn cost(relay: &TestRelay, role: &str, upstream: &str) -> UpstreamCounts {
    assert!(relay.usage.flush());
    let rows = relay.db.upstream_usage(&range(false)).unwrap();
    let model = if role == "stt" {
        "fake-whisper"
    } else {
        "fake-llm"
    };
    rows.iter()
        .find(|r| r.role == role && r.upstream == upstream && r.model == model)
        .map(|r| r.counts)
        .unwrap_or_default()
}

fn told(times: u64) -> TokenCounts {
    TokenCounts {
        input: 11 * times,
        output: 7 * times,
        ..TokenCounts::default()
    }
}

fn utterance(audio_ms: u64, tokens: TokenCounts) -> UsageCounts {
    UsageCounts {
        utterances: 1,
        audio_ms,
        tokens,
        ..UsageCounts::default()
    }
}

/// 0.5초 조각이 업스트림에 가는 길이. Opus 프레임에 맞춰 조금 길다.
const HALF: u64 = 513;

/// 0.5초 조각 `n` 개를 보낸 세션.
async fn spoken(client: &Client, n: u32) -> String {
    // 인코딩을 세션을 열기 전에 마친다. 바쁜 기계에서 그 사이에 세션이 버려지지 않게 한다.
    let audio = opus_chunk(0.5);
    let session = client.open_ok(&bundle()).await;
    for i in 0..n {
        let reply = client.chunk(&session, i, audio.clone()).await;
        assert_eq!(reply.status, 200, "{reply:?}");
    }
    session
}

async fn cancel(client: &Client, session: &str) {
    let reply = client
        .post_json(&path::cancel(session), &Empty::default())
        .await;
    assert_eq!(reply.status, 200);
}

/// 전사한 조각이 `ms` 만큼 원가에 적힐 때까지 기다린다.
async fn wait_transcribed(relay: &TestRelay, upstream: &str, ms: u64) {
    let started = Instant::now();
    while cost(relay, "stt", upstream).audio_ms < ms {
        assert!(started.elapsed() < Duration::from_secs(10), "never {ms} ms");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn an_utterance_is_used_once_and_every_upstream_call_is_a_cost() {
    let broken = FakeUpstream::start();
    broken.state.fail.store(true, Ordering::SeqCst);
    let cut = FakeUpstream::start();
    cut.state.cut.store(true, Ordering::SeqCst);
    // 출력 검사가 버리는 답(원문보다 훨씬 길다).
    let wrong = FakeUpstream::start();
    *wrong.state.llm_suffix.lock().unwrap() = " 전혀 다른 말을 길게 덧붙인다".repeat(30);
    let good = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(
        &[("broken", &broken), ("whisper", &good)],
        &[
            ("dead", &broken),
            ("cut", &cut),
            ("wrong", &wrong),
            ("ollama", &good),
        ],
    ));
    let client = relay.client(&relay.token("laptop"));
    let session = spoken(&client, 2).await;
    // 같은 순번을 다시 보내도 앞 답을 돌려줄 뿐이다.
    client.chunk(&session, 1, opus_chunk(0.5)).await;
    let outcome = client.finish(&session, 2).await;
    assert_eq!(
        outcome.body["trace"]["llm_upstream"], "ollama",
        "{outcome:?}"
    );

    assert_eq!(used(&relay), utterance(2 * HALF, told(1)));
    let refused = UpstreamCounts {
        calls: 1,
        failed_calls: 1,
        ..UpstreamCounts::default()
    };
    assert_eq!(cost(&relay, "stt", "broken"), refused);
    assert_eq!(
        cost(&relay, "stt", "whisper"),
        UpstreamCounts {
            calls: 2,
            audio_ms: 2 * HALF,
            ..UpstreamCounts::default()
        }
    );
    assert_eq!(cost(&relay, "llm", "dead"), refused);
    let answered = UpstreamCounts {
        calls: 1,
        tokens: told(1),
        ..UpstreamCounts::default()
    };
    let truncated = UpstreamCounts {
        failed_calls: 1,
        ..answered
    };
    assert_eq!(cost(&relay, "llm", "cut"), truncated);
    assert_eq!(cost(&relay, "llm", "wrong"), answered);
    assert_eq!(cost(&relay, "llm", "ollama"), answered);
}

#[tokio::test]
async fn token_counts_the_upstream_does_not_tell_are_estimated_apart() {
    let fake = FakeUpstream::start();
    fake.state.no_token_counts.store(true, Ordering::SeqCst);
    let relay = TestRelay::start(&yaml(&[("whisper", &fake)], &[("ollama", &fake)]));
    let client = relay.client(&relay.token("laptop"));
    let session = spoken(&client, 1).await;
    let outcome = client.finish(&session, 1).await;
    // 기기에 돌려주는 트레이스에는 추정값을 넣지 않는다.
    assert!(
        outcome.body["trace"]["llm_input_tokens"].is_null(),
        "{outcome:?}"
    );
    let tokens = used(&relay).tokens;
    assert_eq!((tokens.input, tokens.output), (0, 0));
    assert!(tokens.estimated_input > 0 && tokens.estimated_output > 0);
    let call = cost(&relay, "llm", "ollama");
    assert_eq!((call.tokens, call.unknown_token_calls), (tokens, 0));
}

#[tokio::test]
async fn a_timed_out_cleanup_is_a_cost_of_unknown_size_and_the_text_still_arrives() {
    let stt = FakeUpstream::start();
    let slow = FakeUpstream::start();
    slow.state.slow.store(true, Ordering::SeqCst);
    let yaml = yaml(&[("whisper", &stt)], &[("slow", &slow)]).replace(
        "model: fake-llm\n    timeout_ms: 3000",
        "model: fake-llm\n    timeout_ms: 100",
    );
    let relay = TestRelay::start(&yaml);
    let client = relay.client(&relay.token("laptop"));
    let session = spoken(&client, 1).await;
    let outcome = client.finish(&session, 1).await;
    assert_eq!(outcome.body["status"], "fallback", "{outcome:?}");
    assert_eq!(used(&relay), utterance(HALF, TokenCounts::default()));
    let call = cost(&relay, "llm", "slow");
    assert_eq!(
        (call.calls, call.failed_calls, call.unknown_token_calls),
        (1, 1, 1)
    );
    assert!(call.tokens.estimated_input > 0);
    assert_eq!(call.tokens.estimated_output, 0);
}

#[tokio::test]
async fn a_session_the_server_failed_is_not_used() {
    let broken = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("only", &broken)], &[]));
    let client = relay.client(&relay.token("laptop"));
    let session = spoken(&client, 1).await;
    wait_transcribed(&relay, "only", HALF).await;
    broken.state.fail.store(true, Ordering::SeqCst);
    client.chunk(&session, 1, opus_chunk(0.5)).await;
    assert_eq!(client.finish(&session, 2).await.error(), "stt_failed");
    assert_eq!(used(&relay), UsageCounts::default());
    let call = cost(&relay, "stt", "only");
    assert_eq!((call.calls, call.failed_calls, call.audio_ms), (2, 1, HALF));
}

#[tokio::test]
async fn cancelled_abandoned_and_closed_sessions_count_what_was_transcribed() {
    let stt = FakeUpstream::start();
    let settings = SessionSettings {
        idle: Duration::from_secs(4),
        sweep_every: Duration::from_millis(20),
        ..SessionSettings::default()
    };
    let relay = TestRelay::start_with(
        &yaml(&[("whisper", &stt)], &[]),
        RelayOptions {
            settings,
            ..RelayOptions::default()
        },
    );
    let client = relay.client(&relay.token("laptop"));

    // 아무것도 전사하지 않고 취소하면 적지 않는다.
    let empty = spoken(&client, 0).await;
    cancel(&client, &empty).await;
    assert_eq!(used(&relay), UsageCounts::default());

    let cancelled = spoken(&client, 1).await;
    wait_transcribed(&relay, "whisper", HALF).await;
    cancel(&client, &cancelled).await;
    // 두 번 취소해도 한 번이다.
    cancel(&client, &cancelled).await;
    assert_eq!(used(&relay), utterance(HALF, TokenCounts::default()));

    // 기기가 사라졌다.
    spoken(&client, 1).await;
    wait_transcribed(&relay, "whisper", 2 * HALF).await;
    let started = Instant::now();
    while !relay.state.sessions().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(20));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let both = used_after_sweep(&relay, 2).await;
    assert_eq!((both.utterances, both.audio_ms), (2, 2 * HALF));

    // 서버가 멈춘다.
    spoken(&client, 1).await;
    wait_transcribed(&relay, "whisper", 3 * HALF).await;
    relay.state.sessions().close_all();
    let all = used(&relay);
    assert_eq!((all.utterances, all.audio_ms), (3, 3 * HALF));
}

/// 기기가 `finish` 의 답을 기다리다 끊었다. 세션은 방치된 것으로 끝나고, 부르던 정리는 원가로 남는다.
#[tokio::test]
async fn a_device_that_hangs_up_during_finish_is_counted_once() {
    let stt = FakeUpstream::start();
    let slow = FakeUpstream::start();
    slow.state.slow.store(true, Ordering::SeqCst);
    let settings = SessionSettings {
        idle: Duration::from_secs(4),
        sweep_every: Duration::from_millis(20),
        ..SessionSettings::default()
    };
    let relay = TestRelay::start_with(
        &yaml(&[("whisper", &stt)], &[("slow", &slow)]),
        RelayOptions {
            settings,
            ..RelayOptions::default()
        },
    );
    let client = relay.client(&relay.token("laptop"));
    let session = spoken(&client, 1).await;
    wait_transcribed(&relay, "whisper", HALF).await;
    let hung_up = tokio::time::timeout(Duration::from_millis(400), client.finish(&session, 1));
    assert!(hung_up.await.is_err());
    let started = Instant::now();
    while !relay.state.sessions().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(20));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        used_after_sweep(&relay, 1).await,
        utterance(HALF, TokenCounts::default())
    );
    let call = cost(&relay, "llm", "slow");
    assert_eq!((call.calls, call.unknown_token_calls), (1, 1));
}

#[tokio::test]
async fn gateway_requests_are_used_when_they_answer() {
    let broken = FakeUpstream::start();
    broken.state.fail.store(true, Ordering::SeqCst);
    let good = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(
        &[("broken", &broken), ("whisper", &good)],
        &[("dead", &broken), ("ollama", &good)],
    ));
    let client = relay.client(&relay.token("laptop"));
    assert_eq!(client.transcribe().await.status, 200);
    assert_eq!(client.chat().await.status, 200);
    let expected = UsageCounts {
        gateway_requests: 2,
        audio_ms: 1_000,
        tokens: told(1),
        ..UsageCounts::default()
    };
    assert_eq!(used(&relay), expected);
    assert_eq!(cost(&relay, "stt", "broken").failed_calls, 1);
    assert_eq!(cost(&relay, "stt", "whisper").audio_ms, 1_000);
    assert_eq!(cost(&relay, "llm", "ollama").tokens, told(1));

    // 모두 실패한 요청은 원가만이다.
    good.state.fail.store(true, Ordering::SeqCst);
    assert!(client.transcribe().await.status >= 500);
    assert!(client.chat().await.status >= 500);
    assert_eq!(used(&relay), expected);
    assert_eq!(cost(&relay, "llm", "ollama").calls, 2);
}

#[tokio::test]
async fn sync_requests_are_counted_by_device_and_unknown_tokens_are_not() {
    let relay = TestRelay::start("");
    let token = relay.token_of_new_account("DEV1");
    let client = relay.client(&token);
    for _ in 0..3 {
        client.post_json("/v1/devices", &Empty::default()).await;
    }
    let stranger = relay.client("nobody");
    let refused = stranger.post_json("/v1/devices", &Empty::default()).await;
    assert_eq!(refused.status, 401);
    assert!(relay.usage.flush());
    let rows = relay.db.usage(&range(true)).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0.device_id.as_deref(), Some("DEV1"));
    assert_eq!(rows[0].1.sync_requests, 3);
}

/// 가장 중요한 약속: 사용량을 쓸 수 없어도, 쓰는 쪽이 DB 를 기다리는 동안에도 받아쓰기는 그대로 된다. 쓸 수 있게 되면 그
/// 사이의 몫이 한 번만 적힌다.
#[tokio::test(flavor = "multi_thread")]
async fn dictation_goes_on_while_usage_cannot_be_written() {
    let fake = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &fake)], &[("ollama", &fake)]));
    let client = relay.client(&relay.token("laptop"));
    let mut other = rusqlite::Connection::open(relay.data_dir().join(DB_FILE)).unwrap();
    // 마지막 접속도 고칠 때가 됐다. 토큰을 확인할 때마다 쓰려고 한다.
    other
        .execute("UPDATE device SET last_seen_at = 0", [])
        .unwrap();

    // 다른 프로세스가 쓰기 잠금을 쥐었다. 앞의 발화가 메모리에 있어 쓰는 쪽은 그것을 기다린다.
    let held = other
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let first = spoken(&client, 1).await;
    assert_eq!(client.finish(&first, 1).await.status, 200);
    // 쓰는 쪽은 한 번에 5초씩, 쉬지 않고 기다린다. 받아쓰기의 요청 다섯이 그것을 기다린다면 20초가 넘는다.
    let stop = Arc::new(AtomicBool::new(false));
    let writer = {
        let (usage, stop) = (relay.usage.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                assert!(!usage.flush(), "the write went through a held lock");
            }
        })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    let started = Instant::now();
    let second = spoken(&client, 3).await;
    let outcome = client.finish(&second, 3).await;
    let took = started.elapsed();
    assert_eq!(
        (outcome.status, &outcome.body["status"]),
        (200, &"ok".into())
    );
    assert!(took < Duration::from_secs(15), "dictation waited: {took:?}");
    stop.store(true, Ordering::SeqCst);
    writer.join().unwrap();
    drop(held);

    // 디스크가 찬 것처럼 쓰기마다 실패한다.
    other
        .execute_batch(
            "CREATE TRIGGER full BEFORE INSERT ON upstream_day BEGIN SELECT RAISE(ABORT, 'full'); END",
        )
        .unwrap();
    assert!(!relay.usage.flush());
    let third = spoken(&client, 1).await;
    assert_eq!(client.finish(&third, 1).await.status, 200);
    assert!(!relay.usage.flush());
    assert!(
        relay.db.usage(&range(false)).unwrap().is_empty(),
        "half a write"
    );

    other.execute_batch("DROP TRIGGER full").unwrap();
    let total = used(&relay);
    assert_eq!((total.utterances, total.audio_ms), (3, 5 * HALF));
    assert_eq!(total.tokens, told(3));
    assert_eq!(cost(&relay, "stt", "whisper").calls, 5);
}

/// 쓰기 전에 지운 계정의 몫이 다른 계정의 쓰기를 막지 않는다. 적힌 것은 계정과 함께 지워진다.
#[tokio::test]
async fn a_deleted_account_takes_its_usage_along() {
    let relay = TestRelay::start("");
    let mut accounts = Vec::new();
    for _ in 0..2 {
        let token = relay.token_of_new_account("DEV1");
        accounts.push((relay.owner(&token).0, relay.client(&token)));
    }
    let ask = async |client: &Client| client.post_json("/v1/devices", &Empty::default()).await;
    for (_, client) in &accounts {
        ask(client).await;
    }
    relay.db.delete_account(&accounts[0].0).unwrap();
    assert!(relay.usage.flush());
    let rows = relay.db.usage(&range(false)).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0.account_id, accounts[1].0);
    relay.db.delete_account(&accounts[1].0).unwrap();
    let left: i64 = rusqlite::Connection::open(relay.data_dir().join(DB_FILE))
        .unwrap()
        .query_row("SELECT count(*) FROM usage_day", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn totals_older_than_thirteen_months_are_deleted() {
    let relay = TestRelay::start("");
    let token = relay.token("laptop");
    let (account, device) = relay.owner(&token);
    let db = rusqlite::Connection::open(relay.data_dir().join(DB_FILE)).unwrap();
    for day in ["2025-11-24", "2025-11-25", "2026-12-25"] {
        db.execute(
            "INSERT INTO usage_day (account_id, device_id, day) VALUES (?1, ?2, ?3)",
            [&account, &device, day],
        )
        .unwrap();
        db.execute(
            "INSERT INTO upstream_day (account_id, device_id, day, role, upstream, model)
             VALUES (?1, ?2, ?3, 'stt', 'u', 'm')",
            [&account, &device, day],
        )
        .unwrap();
    }
    relay.usage.prune("2026-12-25".parse().unwrap());
    for table in ["usage_day", "upstream_day"] {
        let (rows, oldest): (i64, String) = db
            .query_row(
                &format!("SELECT count(*), min(day) FROM {table}"),
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((rows, oldest.as_str()), (2, "2025-11-25"), "{table}");
    }
    assert!(today().year() >= 2026);
}
