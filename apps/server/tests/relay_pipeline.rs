//! 통합 처리 세션의 맞물림 시험: 루프백에 띄운 실제 릴레이와 가짜 업스트림 HTTP 서버(docs/guides/design/relay.md
//! 「릴레이 서버」).

mod support;

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;
use support::relay::*;
use talkloft_relay::SessionSettings;
use talkloft_relay::{RelayConfig, Upstreams};
use talkloft_relay_proto::{Empty, PROTOCOL_VERSION, UpstreamStatus, path};

#[tokio::test]
async fn a_session_transcribes_each_chunk_replaces_and_cleans_with_core() {
    let stt = FakeUpstream::start();
    let llm = FakeUpstream::start();
    *llm.state.llm_suffix.lock().unwrap() = ".".to_owned();
    stt.say(&["리액트 훅을 고쳤어 오늘", "useEffect 도 다시 봤어"]);
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[("ollama", &llm)]));
    let client = relay.client(&relay.token("laptop"));

    let session = client.open_ok(&bundle()).await;
    assert_eq!(session.len(), 26);
    let first = client.chunk(&session, 0, opus_chunk(1.0)).await;
    assert_eq!(first.status, 200, "{first:?}");
    assert_eq!(first.body["protocol"], json!(PROTOCOL_VERSION));
    let second = client.chunk(&session, 1, opus_chunk(0.5)).await;
    assert_eq!(second.status, 200, "{second:?}");
    let outcome = client.finish(&session, 2).await;
    assert_eq!(outcome.status, 200, "{outcome:?}");
    let body = &outcome.body;
    assert_eq!(
        body["raw_text"],
        "리액트 훅을 고쳤어 오늘 useEffect 도 다시 봤어"
    );
    assert_eq!(
        body["replaced_text"],
        "React 훅을 고쳤어 오늘 useEffect 도 다시 봤어"
    );
    assert_eq!(
        body["final_text"],
        "React 훅을 고쳤어 오늘 useEffect 도 다시 봤어."
    );
    assert_eq!(body["status"], "ok");
    let trace = &body["trace"];
    assert_eq!(trace["chunks"].as_array().unwrap().len(), 2);
    assert_eq!(trace["chunks"][0]["upstream"], "whisper");
    assert_eq!(trace["chunks"][1]["text"], "useEffect 도 다시 봤어");
    assert_eq!(trace["llm_upstream"], "ollama");
    assert_eq!(trace["llm_model"], "fake-llm");
    assert_eq!(trace["llm_input_tokens"], 11);
    assert_eq!(trace["llm_attempts"][0]["outcome"], "ok");
    assert!(
        trace["prompt_version_id"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
    // 둘째 조각은 앞 조각 글을 문맥으로 받았다(core 의 StreamingTranscriber).
    let prompts = stt.state.stt_prompts.lock().unwrap().clone();
    assert_eq!(prompts.len(), 2);
    assert!(
        prompts[1]
            .as_deref()
            .unwrap_or("")
            .contains("리액트 훅을 고쳤어"),
        "{prompts:?}"
    );
    assert_eq!(
        stt.state.stt_languages.lock().unwrap()[0].as_deref(),
        Some("ko")
    );
    // LLM 요청의 system 은 묶음의 사전 용어를 실었다(core 의 프롬프트 조립).
    let bodies = llm.state.llm_bodies.lock().unwrap().clone();
    assert!(
        bodies[0]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("useEffect")
    );
    // 세션은 끝났다.
    assert!(relay.state.sessions().is_empty());
    assert_eq!(client.finish(&session, 2).await.error(), "not_found");
}

#[tokio::test]
async fn the_same_chunk_number_gets_the_same_answer_and_gaps_are_refused() {
    let stt = FakeUpstream::start();
    let llm = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[("ollama", &llm)]));
    let client = relay.client(&relay.token("laptop"));
    let session = client.open_ok(&bundle()).await;

    let first = client.chunk(&session, 0, opus_chunk(0.5)).await;
    let again = client.chunk(&session, 0, opus_chunk(0.5)).await;
    assert_eq!(first.body, again.body);
    let gap = client.chunk(&session, 2, opus_chunk(0.5)).await;
    assert_eq!((gap.status, gap.error()), (400, "bad_request"));
    let garbage = client.chunk(&session, 1, vec![0, 5, 1, 2]).await;
    assert_eq!((garbage.status, garbage.error()), (400, "bad_request"));
    let wrong_count = client.finish(&session, 3).await;
    assert_eq!(
        (wrong_count.status, wrong_count.error()),
        (400, "bad_request")
    );
    // 다시 보낸 조각은 한 번만 전사됐다.
    let outcome = client.finish(&session, 1).await;
    assert_eq!(outcome.status, 200, "{outcome:?}");
    assert_eq!(stt.state.stt_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_chunk_longer_than_the_audio_limit_is_too_large() {
    let stt = FakeUpstream::start();
    let relay = TestRelay::start_with(
        &yaml(&[("whisper", &stt)], &[]),
        RelayOptions {
            settings: SessionSettings {
                max_chunk_ms: 1_000,
                ..SessionSettings::default()
            },
            ..RelayOptions::default()
        },
    );
    let client = relay.client(&relay.token("laptop"));
    let session = client.open_ok(&bundle()).await;
    let long = client.chunk(&session, 0, opus_chunk(2.0)).await;
    assert_eq!((long.status, long.error()), (413, "too_large"));
}

#[tokio::test]
async fn a_failing_stt_upstream_falls_to_the_next_and_is_traced() {
    let broken = FakeUpstream::start();
    broken.state.fail.store(true, Ordering::SeqCst);
    let good = FakeUpstream::start();
    good.say(&["두 번째 업스트림이 받아 적었다"]);
    let llm = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(
        &[("first", &broken), ("second", &good)],
        &[("ollama", &llm)],
    ));
    let client = relay.client(&relay.token("laptop"));
    let session = client.open_ok(&bundle()).await;
    client.chunk(&session, 0, opus_chunk(0.5)).await;
    client.chunk(&session, 1, opus_chunk(0.5)).await;
    let outcome = client.finish(&session, 2).await;
    assert_eq!(outcome.status, 200, "{outcome:?}");
    let trace = &outcome.body["trace"];
    assert_eq!(trace["chunks"][0]["upstream"], "second");
    let failed = trace["stt_failed_attempts"].as_array().unwrap();
    // 첫 조각에서 실패한 칸은 이 세션의 남은 조각에서 건너뛴다(core 그대로).
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(failed[0]["upstream"], "first");
    assert_eq!(failed[0]["outcome"], "unavailable");
    assert_eq!(failed[0]["chunk"], 0);
    assert_eq!(broken.state.stt_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn every_stt_upstream_failing_is_an_utterance_failure() {
    let broken = FakeUpstream::start();
    broken.state.fail.store(true, Ordering::SeqCst);
    let llm = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("only", &broken)], &[("ollama", &llm)]));
    let client = relay.client(&relay.token("laptop"));
    let session = client.open_ok(&bundle()).await;
    client.chunk(&session, 0, opus_chunk(0.5)).await;
    let outcome = client.finish(&session, 1).await;
    assert_eq!((outcome.status, outcome.error()), (502, "stt_failed"));
}

#[tokio::test]
async fn a_down_upstream_is_skipped_and_traced_as_skipped_down() {
    let down = FakeUpstream::start();
    down.state.models_down.store(true, Ordering::SeqCst);
    let up = FakeUpstream::start();
    up.say(&["살아 있는 업스트림이 받아 적었다"]);
    let llm_down = FakeUpstream::start();
    llm_down.state.models_down.store(true, Ordering::SeqCst);
    let llm = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(
        &[("down", &down), ("up", &up)],
        &[("llm-down", &llm_down), ("llm-up", &llm)],
    ));
    relay.wait_status("down", UpstreamStatus::Down).await;
    relay.wait_status("llm-down", UpstreamStatus::Down).await;
    relay.wait_status("up", UpstreamStatus::Up).await;
    let client = relay.client(&relay.token("laptop"));
    let session = client.open_ok(&bundle()).await;
    client.chunk(&session, 0, opus_chunk(0.5)).await;
    let outcome = client.finish(&session, 1).await;
    assert_eq!(outcome.status, 200, "{outcome:?}");
    let trace = &outcome.body["trace"];
    assert_eq!(
        trace["stt_failed_attempts"],
        json!([{ "chunk": 0, "upstream": "down", "outcome": "skipped_down", "elapsed_ms": 0 }])
    );
    assert_eq!(trace["llm_attempts"][0]["outcome"], "skipped_down");
    assert_eq!(trace["llm_attempts"][0]["upstream"], "llm-down");
    assert_eq!(trace["llm_attempts"][1]["upstream"], "llm-up");
    assert_eq!(trace["llm_upstream"], "llm-up");
    assert_eq!(down.state.stt_calls.load(Ordering::SeqCst), 0);
    assert_eq!(llm_down.state.llm_calls.load(Ordering::SeqCst), 0);

    // 다시 살아나면 다음 세션부터 쓴다.
    down.state.models_down.store(false, Ordering::SeqCst);
    relay.wait_status("down", UpstreamStatus::Up).await;
    let session = client.open_ok(&bundle()).await;
    client.chunk(&session, 0, opus_chunk(0.5)).await;
    let outcome = client.finish(&session, 1).await;
    assert_eq!(outcome.body["trace"]["chunks"][0]["upstream"], "down");
}

#[tokio::test]
async fn no_live_upstream_refuses_the_session_before_any_chunk() {
    let down = FakeUpstream::start();
    down.state.models_down.store(true, Ordering::SeqCst);
    let llm = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("down", &down)], &[("ollama", &llm)]));
    relay.wait_status("down", UpstreamStatus::Down).await;
    let client = relay.client(&relay.token("laptop"));
    let reply = client.open(&open_request(&bundle())).await;
    assert_eq!((reply.status, reply.error()), (503, "no_upstream"));
    assert!(relay.state.sessions().is_empty());

    // LLM 이 모두 꺼졌으면 정리하는 프로필도 거절한다. 정리를 끈 프로필은 받는다.
    let stt = FakeUpstream::start();
    let llm_down = FakeUpstream::start();
    llm_down.state.models_down.store(true, Ordering::SeqCst);
    let relay = TestRelay::start(&yaml(&[("stt", &stt)], &[("llm-down", &llm_down)]));
    relay.wait_status("llm-down", UpstreamStatus::Down).await;
    let client = relay.client(&relay.token("laptop"));
    let reply = client.open(&open_request(&bundle())).await;
    assert_eq!((reply.status, reply.error()), (503, "no_upstream"));
    let mut no_cleanup = bundle();
    no_cleanup.profile.llm.enabled = false;
    let reply = client.open(&open_request(&no_cleanup)).await;
    assert_eq!(reply.status, 201, "{reply:?}");
}

#[tokio::test]
async fn when_every_llm_fails_the_utterance_ends_raw_and_is_not_a_failure() {
    let stt = FakeUpstream::start();
    stt.say(&["리액트 컴포넌트를 나눠 보자 오늘"]);
    let llm = FakeUpstream::start();
    llm.state.fail.store(true, Ordering::SeqCst);
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[("ollama", &llm)]));
    let client = relay.client(&relay.token("laptop"));
    let session = client.open_ok(&bundle()).await;
    client.chunk(&session, 0, opus_chunk(0.5)).await;
    let outcome = client.finish(&session, 1).await;
    assert_eq!(outcome.status, 200, "{outcome:?}");
    assert_eq!(outcome.body["status"], "fallback");
    assert_eq!(
        outcome.body["final_text"],
        "React 컴포넌트를 나눠 보자 오늘"
    );
    assert_eq!(
        outcome.body["trace"]["llm_skipped_reason"],
        "fallback_unavailable"
    );
    assert_eq!(outcome.body["trace"]["llm_upstream"], json!(null));
}

#[tokio::test]
async fn short_utterances_and_silence_follow_the_core_policy() {
    let stt = FakeUpstream::start();
    stt.say(&["네", ""]);
    let llm = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[("ollama", &llm)]));
    let client = relay.client(&relay.token("laptop"));
    let session = client.open_ok(&bundle()).await;
    client.chunk(&session, 0, opus_chunk(0.5)).await;
    let short = client.finish(&session, 1).await;
    assert_eq!(short.body["status"], "ok");
    assert_eq!(short.body["final_text"], "네");
    assert_eq!(short.body["trace"]["llm_skipped_reason"], "short_utterance");

    let session = client.open_ok(&bundle()).await;
    client.chunk(&session, 0, opus_chunk(0.5)).await;
    let empty = client.finish(&session, 1).await;
    assert_eq!(empty.body["status"], "empty");
    assert_eq!(empty.body["final_text"], "");
    assert_eq!(llm.state.llm_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_relay_warms_the_first_keyless_llm_and_cleaning_waits_for_it() {
    let stt = FakeUpstream::start();
    stt.say(&["모델이 올라오기를 기다려서 정리한다 이번에는 조금 길게"]);
    let llm = FakeUpstream::start();
    llm.state.hold_warm_up.store(true, Ordering::SeqCst);
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[("ollama", &llm)]));
    let client = relay.client(&relay.token("laptop"));
    let opened = client.open(&open_request(&bundle())).await;
    assert_eq!(opened.status, 201, "{opened:?}");
    assert_eq!(opened.body["warming"], json!(true));
    let session = opened.body["session_id"].as_str().unwrap().to_owned();
    let ack = client.chunk(&session, 0, opus_chunk(0.5)).await;
    assert_eq!(ack.body["warming"], json!(true));
    // 같은 업스트림의 준비 운전은 겹쳐 보내지 않는다.
    let other = client.open_ok(&bundle()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(llm.state.warm_ups.load(Ordering::SeqCst), 1);

    let finishing = tokio::spawn({
        let client = relay.client(&client.token);
        let session = session.clone();
        async move { client.finish(&session, 1).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    // 준비 운전이 끝나기 전에는 정리 요청을 보내지 않는다(D-60).
    assert_eq!(llm.state.llm_calls.load(Ordering::SeqCst), 0);
    assert!(!finishing.is_finished());
    llm.release_warm_up();
    let outcome = finishing.await.unwrap();
    assert_eq!(outcome.status, 200, "{outcome:?}");
    assert_eq!(outcome.body["status"], "ok");
    assert_eq!(llm.state.llm_calls.load(Ordering::SeqCst), 1);
    let cancelled = client
        .post_json(&path::cancel(&other), &Empty::default())
        .await;
    assert_eq!(cancelled.status, 200);
}

/// 앞 설정의 준비 운전이 끝나지 않은 채 정리 업스트림을 같은 ID 로 바꾼다. 새 발화는 그것을 기다리지 않는다.
#[tokio::test]
async fn a_changed_upstream_does_not_wait_for_the_old_warm_up() {
    for change_address in [true, false] {
        let stt = FakeUpstream::start();
        stt.say(&["설정을 바꾼 뒤에도 정리가 바로 되어야 한다 이번에는 조금 길게"]);
        let old = FakeUpstream::start();
        old.state.hold_warm_up.store(true, Ordering::SeqCst);
        let new = change_address.then(FakeUpstream::start);
        let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[("ollama", &old)]));
        let client = relay.client(&relay.token("laptop"));
        let first = client.open(&open_request(&bundle())).await;
        assert_eq!(first.body["warming"], json!(true));
        for _ in 0..200 {
            if old.state.warm_ups.load(Ordering::SeqCst) == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // 이미 걸린 준비 운전은 둔 채, 뒤의 요청만 바로 답한다.
        old.state.hold_warm_up.store(false, Ordering::SeqCst);

        let llm = new.as_ref().unwrap_or(&old);
        let mut changed = yaml(&[("whisper", &stt)], &[("ollama", llm)]);
        if !change_address {
            changed = changed.replace("fake-llm", "other-llm");
        }
        let config = RelayConfig::parse(Path::new("relay.yaml"), &changed).unwrap();
        relay
            .state
            .replace_upstreams(Upstreams::build(&config).unwrap());

        let session = client.open_ok(&bundle()).await;
        client.chunk(&session, 0, opus_chunk(0.5)).await;
        let outcome = tokio::time::timeout(Duration::from_secs(8), client.finish(&session, 1))
            .await
            .unwrap_or_else(|_| panic!("waited for the old warm-up ({change_address})"));
        assert_eq!(outcome.body["status"], "ok", "{outcome:?}");
        let warm_ups = if change_address { 1 } else { 2 };
        assert_eq!(llm.state.warm_ups.load(Ordering::SeqCst), warm_ups);
        assert_eq!(llm.state.llm_calls.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn idle_sessions_are_dropped() {
    let stt = FakeUpstream::start();
    let relay = TestRelay::start_with(
        &yaml(&[("whisper", &stt)], &[]),
        RelayOptions {
            settings: SessionSettings {
                idle: Duration::from_millis(1_000),
                sweep_every: Duration::from_millis(20),
                ..SessionSettings::default()
            },
            ..RelayOptions::default()
        },
    );
    let client = relay.client(&relay.token("laptop"));
    let session = client.open_ok(&bundle()).await;
    // 요청이 오가는 동안은 살아 있다.
    // 요청 사이 간격의 합(1.5초)이 `idle` 보다 길다 — 요청마다 시계가 다시 간다.
    for n in 0..3 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(client.chunk(&session, n, opus_chunk(0.2)).await.status, 200);
    }
    // 마지막 요청 뒤 `idle` 이 지나면 버린다(부하에서도 늦지 않게 5초까지 기다린다).
    let started = std::time::Instant::now();
    while !relay.state.sessions().is_empty() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the session was not dropped"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        started.elapsed() >= Duration::from_millis(400),
        "dropped too early"
    );
    let late = client.chunk(&session, 3, opus_chunk(0.2)).await;
    assert_eq!((late.status, late.error()), (404, "not_found"));
}

#[tokio::test]
async fn cancelling_drops_the_session() {
    let stt = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[]));
    let client = relay.client(&relay.token("laptop"));
    let session = client.open_ok(&bundle()).await;
    client.chunk(&session, 0, opus_chunk(0.2)).await;
    let reply = client
        .post_json(&path::cancel(&session), &Empty::default())
        .await;
    assert_eq!(reply.status, 200);
    assert!(relay.state.sessions().is_empty());
    assert_eq!(client.finish(&session, 1).await.error(), "not_found");
    // 없는 세션의 취소도 성공이다(최선 노력).
    let again = client
        .post_json(&path::cancel(&session), &Empty::default())
        .await;
    assert_eq!(again.status, 200);
}

#[tokio::test]
async fn protocol_and_schema_mismatches_are_refused() {
    let stt = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[]));
    let client = relay.client(&relay.token("laptop"));
    let mut newer = serde_json::to_value(open_request(&bundle())).unwrap();
    newer["protocol"] = json!(PROTOCOL_VERSION + 1);
    newer["a_field_from_the_future"] = json!(true);
    let reply = client.post_json(path::SESSIONS, &newer).await;
    assert_eq!((reply.status, reply.error()), (400, "protocol"));

    let mut request = open_request(&bundle());
    request.bundle.schema = talkloft_relay::bundle::BUNDLE_SCHEMA + 1;
    let reply = client.open(&request).await;
    assert_eq!((reply.status, reply.error()), (400, "schema"));

    let session = client.open_ok(&bundle()).await;
    let no_header = client
        .send(
            client
                .http
                .post(format!("{}{}", client.url, path::chunk(&session, 0)))
                .header("content-type", talkloft_relay_proto::CHUNK_CONTENT_TYPE)
                .body(opus_chunk(0.2)),
        )
        .await;
    assert_eq!((no_header.status, no_header.error()), (400, "protocol"));
}

#[tokio::test]
async fn the_open_body_may_be_gzipped_but_not_a_bomb() {
    use std::io::Write;
    let stt = FakeUpstream::start();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[]));
    let client = relay.client(&relay.token("laptop"));
    let gzip = |bytes: &[u8]| {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    };
    let body = serde_json::to_vec(&open_request(&bundle())).unwrap();
    let reply = client
        .send(
            client
                .http
                .post(format!("{}{}", client.url, path::SESSIONS))
                .header("content-type", "application/json")
                .header("content-encoding", "gzip")
                .body(gzip(&body)),
        )
        .await;
    assert_eq!(reply.status, 201, "{reply:?}");

    // 푼 크기가 상한을 넘으면 413(압축본은 작아도).
    let mut big = bundle();
    big.dictionary.vocabulary = vec!["a".repeat(1024); 1100];
    let body = serde_json::to_vec(&open_request(&big)).unwrap();
    let packed = gzip(&body);
    assert!(packed.len() < 64 * 1024);
    let reply = client
        .send(
            client
                .http
                .post(format!("{}{}", client.url, path::SESSIONS))
                .header("content-encoding", "gzip")
                .body(packed),
        )
        .await;
    assert_eq!((reply.status, reply.error()), (413, "too_large"));
}

#[tokio::test]
async fn open_sessions_are_capped_per_device_and_overall() {
    let stt = FakeUpstream::start();
    let relay = TestRelay::start_with(
        &yaml(&[("whisper", &stt)], &[]),
        RelayOptions {
            settings: SessionSettings {
                max_sessions: 3,
                max_sessions_per_device: 2,
                ..SessionSettings::default()
            },
            ..RelayOptions::default()
        },
    );
    let phone = relay.client(&relay.token("phone"));
    let laptop = relay.client(&relay.token("laptop"));
    let first = phone.open_ok(&bundle()).await;
    phone.open_ok(&bundle()).await;
    // 같은 기기의 셋째는 429(분류는 too_large — 기기는 단계별로 폴백한다).
    let third = phone.open(&open_request(&bundle())).await;
    assert_eq!((third.status, third.error()), (429, "too_large"));
    // 다른 기기는 열 수 있지만, 전체 상한(3)에 닿으면 그 기기도 429 다.
    laptop.open_ok(&bundle()).await;
    let over = laptop.open(&open_request(&bundle())).await;
    assert_eq!((over.status, over.error()), (429, "too_large"));
    assert_eq!(relay.state.sessions().len(), 3);
    // 하나가 끝나면 자리가 난다.
    let reply = phone
        .post_json(&path::cancel(&first), &Empty::default())
        .await;
    assert_eq!(reply.status, 200);
    phone.open_ok(&bundle()).await;
}

#[tokio::test]
async fn a_session_has_chunk_count_and_total_audio_limits() {
    let stt = FakeUpstream::start();
    let relay = TestRelay::start_with(
        &yaml(&[("whisper", &stt)], &[]),
        RelayOptions {
            settings: SessionSettings {
                max_chunks: 2,
                max_session_audio_ms: 1_500,
                ..SessionSettings::default()
            },
            ..RelayOptions::default()
        },
    );
    let client = relay.client(&relay.token("laptop"));

    // 조각 수: 셋째 조각은 413.
    let session = client.open_ok(&bundle()).await;
    assert_eq!(client.chunk(&session, 0, opus_chunk(0.2)).await.status, 200);
    assert_eq!(client.chunk(&session, 1, opus_chunk(0.2)).await.status, 200);
    let third = client.chunk(&session, 2, opus_chunk(0.2)).await;
    assert_eq!((third.status, third.error()), (413, "too_large"));
    assert_eq!(client.finish(&session, 2).await.status, 200);

    // 오디오 총길이: 1초 + 1초는 1.5초를 넘는다. 거절된 조각은 받지 않은 것이라 세션은 1조각으로 끝난다.
    let session = client.open_ok(&bundle()).await;
    assert_eq!(client.chunk(&session, 0, opus_chunk(1.0)).await.status, 200);
    let long = client.chunk(&session, 1, opus_chunk(1.0)).await;
    assert_eq!((long.status, long.error()), (413, "too_large"));
    let outcome = client.finish(&session, 1).await;
    assert_eq!(outcome.status, 200, "{outcome:?}");
    assert_eq!(outcome.body["trace"]["chunks"].as_array().unwrap().len(), 1);
}
