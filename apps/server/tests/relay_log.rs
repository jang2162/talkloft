//! 카나리아 누출 시험(D-74 「신뢰 경계」, 규칙 3·4): 받아쓴 글·사전·지시문·선택 텍스트·게이트웨이 본문에 카나리아
//! 문자열을 실어 통합 처리와 게이트웨이를 끝까지 돌리고, 그것이 로그(모든 수준)·계정 DB·데이터 폴더·임시 폴더·오류 응답
//! 어디에도 없는지 본다. 전역 로그 받개를 걸므로 시험 파일을 따로 둔다.

mod support;

use std::io::Write;
use std::sync::{Arc, Mutex};

use serde_json::json;
use support::relay::*;
use talkloft_relay::http::REQUEST_LOG_TARGET;
use talkloft_relay_proto::path;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

const CANARIES: [&str; 10] = [
    "VOCABCANARY",
    "REPLACEMATCHCANARY",
    "REPLACETOCANARY",
    "INSTRUCTIONCANARY",
    "RULESCANARY",
    "SELECTEDCANARY",
    "SPOKENCANARY",
    "CLEANEDCANARY",
    "GATEWAYPROMPTCANARY",
    "GATEWAYCHATCANARY",
];

fn files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files_under(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn transcripts_dictionary_and_prompts_never_reach_logs_disk_or_error_bodies() {
    let captured = Captured::default();
    let writer = captured.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let stt = FakeUpstream::start();
    stt.say(&[
        "리액트 SPOKENCANARY 를 고쳤어 REPLACEMATCHCANARY 오늘",
        "VOCABCANARY 도 다시 봤어 SPOKENCANARY",
        "게이트웨이 SPOKENCANARY 글",
    ]);
    let llm = FakeUpstream::start();
    *llm.state.llm_suffix.lock().unwrap() = " CLEANEDCANARY".to_owned();
    let relay = TestRelay::start(&yaml(&[("whisper", &stt)], &[("ollama", &llm)]));
    // 릴레이를 띄운 뒤 임시 폴더를 빈 폴더로 바꾼다 — 릴레이가 임시 파일을 쓰면 여기에 남는다.
    let tmp = tempfile::tempdir().unwrap();
    // SAFETY: 이 시험 바이너리의 시험은 이것 하나다.
    unsafe { std::env::set_var("TMPDIR", tmp.path()) };
    let token = relay.token("canary-phone");
    let client = relay.client(&token);

    let mut bundle = bundle();
    bundle.dictionary = serde_json::from_value(json!({
        "vocabulary": ["VOCABCANARY", "React"],
        "replacements": [{ "match": "REPLACEMATCHCANARY", "to": "REPLACETOCANARY" }],
    }))
    .unwrap();
    bundle.profile.llm.instructions = Some("INSTRUCTIONCANARY 를 지킨다".into());
    bundle.prompts.rules = Some("RULESCANARY".into());
    bundle.selected_text = Some("선택한 글 SELECTEDCANARY 이다".into());

    let outcome = rt.block_on(async {
        let session = client.open_ok(&bundle).await;
        client.chunk(&session, 0, opus_chunk(0.5)).await;
        client.chunk(&session, 1, opus_chunk(0.5)).await;
        client.finish(&session, 2).await
    });
    assert_eq!(outcome.status, 200, "{outcome:?}");
    // 결과에는 내용이 있다 — 시험이 실제로 카나리아를 지나게 했다.
    assert!(outcome.text.contains("REPLACETOCANARY") && outcome.text.contains("CLEANEDCANARY"));
    let sent = llm.state.llm_bodies.lock().unwrap()[0].to_string();
    for canary in [
        "INSTRUCTIONCANARY",
        "RULESCANARY",
        "SELECTEDCANARY",
        "VOCABCANARY",
    ] {
        assert!(sent.contains(canary), "the LLM request lacks {canary}");
    }

    // 오류 응답은 받은 내용을 되읊지 않는다.
    let errors = rt.block_on(async {
        let mut replies = Vec::new();
        let mut broken = serde_json::to_value(open_request(&bundle)).unwrap();
        broken["bundle"]["value"]["profile"]["llm"]["instructions"] = json!(["INSTRUCTIONCANARY"]);
        replies.push(client.post_json(path::SESSIONS, &broken).await);
        let mut unknown = serde_json::to_value(open_request(&bundle)).unwrap();
        unknown["bundle"]["value"]["SELECTEDCANARY"] = json!("SELECTEDCANARY");
        replies.push(client.post_json(path::SESSIONS, &unknown).await);
        // serde 는 틀린 꼴의 글자 값을 문구에 되읊는다(`invalid type: string "…"`). 릴레이는 종류와 자리만 싣는다.
        let mut mistyped = serde_json::to_value(open_request(&bundle)).unwrap();
        mistyped["utterance"]["started_at_ms"] = json!("SELECTEDCANARY");
        replies.push(client.post_json(path::SESSIONS, &mistyped).await);
        replies.push(
            client
                .post_json(
                    "/v1/chat/completions",
                    &json!({ "messages": [], "max_tokens": "GATEWAYCHATCANARY" }),
                )
                .await,
        );
        let session = client.open_ok(&bundle).await;
        replies.push(client.chunk(&session, 0, b"SPOKENCANARY not opus".to_vec()).await);
        replies.push(
            client
                .post_json(
                    "/v1/chat/completions",
                    &json!({ "messages": [{ "role": "GATEWAYCHATCANARY", "content": "GATEWAYCHATCANARY" }] }),
                )
                .await,
        );
        replies
    });
    for reply in &errors {
        assert!(reply.status >= 400, "{reply:?}");
        for canary in CANARIES {
            assert!(
                !reply.text.contains(canary),
                "error body has {canary}: {}",
                reply.text
            );
        }
    }

    // 게이트웨이도 본문을 남기지 않는다.
    rt.block_on(async {
        let wav = talkloft_llm::encode_wav(&vec![0.1f32; 8000]);
        let form = reqwest::multipart::Form::new()
            .part("file", reqwest::multipart::Part::bytes(wav).file_name("a.wav"))
            .text("prompt", "GATEWAYPROMPTCANARY");
        let reply = client
            .send(
                client
                    .http
                    .post(format!("{}/v1/audio/transcriptions", client.url))
                    .multipart(form),
            )
            .await;
        assert_eq!(reply.status, 200, "{reply:?}");
        let reply = client
            .post_json(
                "/v1/chat/completions",
                &json!({ "messages": [{ "role": "user", "content": "<TRANSCRIPT>GATEWAYCHATCANARY</TRANSCRIPT>" }] }),
            )
            .await;
        assert_eq!(reply.status, 200, "{reply:?}");
    });

    // 사용량은 적히고(아래에서 DB 파일을 본다), 명령의 출력에도 내용이 없다.
    assert!(relay.usage.flush());
    for args in [["--by-device", "--json"], ["--by-device", "--upstream"]] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_talkloft-server"))
            .arg("--data-dir")
            .arg(relay.data_dir())
            .arg("usage")
            .args(args)
            .output()
            .unwrap();
        let shown = String::from_utf8(output.stdout).unwrap();
        assert!(shown.contains("canary-phone"), "{shown}");
        for secret in CANARIES.iter().copied().chain([token.as_str()]) {
            assert!(!shown.contains(secret), "usage prints {secret}");
        }
    }

    // 데이터 폴더에는 계정 DB 와 `relay.yaml` 만 있고(조각 오디오를 쓰지 않는다), 거기에 내용과 토큰이 없다.
    let (account, device) = relay.owner(&token);
    for file in files_under(relay.data_dir()) {
        let name = file.strip_prefix(relay.data_dir()).unwrap();
        let name = name.to_str().unwrap();
        assert!(
            [
                "server.db",
                "server.db-wal",
                "server.db-shm",
                "server.db.lock",
                "relay/relay.yaml"
            ]
            .contains(&name),
            "unexpected file {name}"
        );
        let bytes = std::fs::read(&file).unwrap();
        for secret in CANARIES.iter().copied().chain([token.as_str()]) {
            assert!(
                !bytes.windows(secret.len()).any(|w| w == secret.as_bytes()),
                "{file:?} has {secret}"
            );
        }
    }
    drop(relay);
    drop(rt);

    let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    // 요청 줄은 남는다(시각·계정·기기·세션 ID·조각 수·크기·업스트림·오류 분류·걸린 시간).
    let request_lines: Vec<&str> = log
        .lines()
        .filter(|l| l.contains(REQUEST_LOG_TARGET))
        .collect();
    assert!(request_lines.len() >= 10, "{log}");
    let finish = request_lines
        .iter()
        .find(|l| l.contains("/finish") && l.contains("status=200"))
        .unwrap();
    for field in [
        &format!("account=\"{account}\""),
        &format!("device=\"{device}\""),
        "session=",
        "chunk=2",
        "upstream=\"ollama\"",
        "request_bytes=",
        "elapsed_ms=",
    ] {
        assert!(finish.contains(field), "{finish}");
    }
    assert!(
        log.contains("session opened") && log.contains("session finished"),
        "{log}"
    );

    for canary in CANARIES {
        assert!(!log.contains(canary), "log contains {canary}:\n{log}");
    }
    assert!(!log.contains(&token), "log contains the token");
    assert!(
        !log.contains("canary-phone"),
        "log contains the device name"
    );
    let leftovers = files_under(tmp.path());
    assert!(leftovers.is_empty(), "temporary files: {leftovers:?}");
}
