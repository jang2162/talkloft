//! `talkloft prompt show`·`replay`·`compare` 를 실행 파일로 끝까지 돌리는 시험(playground.md 「CLI」, D-56 작업 A).
//!
//! 데이터 폴더는 임시 폴더다: 설정 DB는 `common::settings_db`(앱 대신), 기록 DB는 시험이 store 로 만든다. LLM 은 가짜
//! OpenAI 호환 서버(wiremock)다 — 키체인을 읽는 제공자가 체인에 없게 `llm.chain` 을 `[local]` 로 바꾼다.

mod common;

use std::path::{Path, PathBuf};
use std::process::Output;

use common::Sandbox;
use serde_json::Value;
use talkloft_store::{
    NewUtterance, SensitiveText, Store, UtteranceFields, UtteranceId, UtteranceStatus,
};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// 로그에 나오면 안 되는 받아쓴 내용(logging.md 「카나리아」).
const CANARY: &str = "카나리아7f3a 비밀 프로젝트 이름을 말하면 안 돼요";
const INPUT: &str = "음 그 리액트에서 유즈 이펙트 의존성 배열 빼먹으면 어떻게 돼요 카나리아7f3a";
const CLEANED: &str = "리액트에서 유즈 이펙트 의존성 배열 빼먹으면 어떻게 돼요? 카나리아7f3a";

struct Home {
    sandbox: Sandbox,
    server: MockServer,
    ids: Vec<UtteranceId>,
}

fn reply(text: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "model": "fake-llm",
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": text },
            "finish_reason": "stop"
        }],
        "usage": { "prompt_tokens": 50, "completion_tokens": 20 }
    }))
}

impl Home {
    /// 설정 DB(체인 `[local]` → 가짜 서버)와 기록 DB(같은 발화 `traces` 개)를 만든다.
    async fn new(traces: usize) -> Self {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(reply(CLEANED))
            .mount(&server)
            .await;
        let sandbox = Sandbox::new();
        let data = sandbox.path().join("data");
        common::settings_db(
            &data,
            &[
                ("llm.chain", serde_json::json!(["local"])),
                (
                    "llm.providers.local.base_url",
                    Value::from(format!("{}/v1", server.uri())),
                ),
            ],
        );
        let store = Store::open(data.join("talkloft.db")).unwrap();
        let device = store.register_device("test-host").unwrap();
        let mut ids = Vec::new();
        for _ in 0..traces {
            let mut f = UtteranceFields::new(UtteranceStatus::Inserted);
            f.raw_text = Some(SensitiveText::new(INPUT));
            f.replaced_text = Some(SensitiveText::new(INPUT));
            f.final_text = Some(SensitiveText::new(CANARY));
            let id = UtteranceId::new();
            store
                .insert_utterance(&NewUtterance {
                    id,
                    device_id: device.id,
                    fields: f,
                })
                .unwrap();
            ids.push(id);
        }
        drop(store);
        Self {
            sandbox,
            server,
            ids,
        }
    }

    fn data(&self) -> PathBuf {
        self.sandbox.path().join("data")
    }

    fn talkloft(&self, args: &[&str]) -> Output {
        self.sandbox
            .command()
            .args(args)
            .current_dir(self.sandbox.path())
            .output()
            .unwrap()
    }

    /// `--data-dir` 을 붙여 부른다.
    fn run(&self, args: &[&str]) -> Output {
        let data = self.data();
        let mut all = args.to_vec();
        all.extend(["--data-dir", data.to_str().unwrap()]);
        self.talkloft(&all)
    }

    async fn requests(&self) -> usize {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .len()
    }

    /// 기록 DB·설정 DB 파일(`-wal` 포함)의 바이트. 빈 파일은 뺀다 — WAL DB 는 읽기 전용으로 열어도 SQLite 가 빈
    /// `-wal`·`-shm` 을 만든다(playground.md 「CLI」 `traces` 의 규칙). 쓴 것이 있으면 `-wal` 이 비지 않는다.
    fn db_bytes(&self) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        for name in ["talkloft.db", "settings.db"] {
            for suffix in ["", "-wal"] {
                let path = self.data().join(format!("{name}{suffix}"));
                if let Ok(bytes) = std::fs::read(&path)
                    && !bytes.is_empty()
                {
                    out.push((format!("{name}{suffix}"), bytes));
                }
            }
        }
        out
    }

    fn variant(&self, name: &str, yaml: &str) -> PathBuf {
        let path = self.sandbox.path().join(name);
        std::fs::write(&path, yaml).unwrap();
        path
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

fn json_of(o: &Output) -> Value {
    assert!(o.status.success(), "stderr: {}", stderr(o));
    serde_json::from_str(&stdout(o)).unwrap_or_else(|e| panic!("{e}: {}", stdout(o)))
}

/// 실패: 종료 코드가 0이 아니고 표준 출력이 비었다(`--json` 이어도). 표준 오류를 돌려준다.
fn failed(o: &Output) -> String {
    assert!(!o.status.success(), "should fail: {}", stdout(o));
    assert_eq!(stdout(o), "", "실패하면 표준 출력은 비어야 한다");
    stderr(o)
}

// --- prompt show ---

#[tokio::test]
async fn prompt_show_prints_the_assembled_prompt_and_its_layers() {
    let home = Home::new(0).await;
    let json = json_of(&home.run(&["prompt", "show", "--layers", "--json"]));
    assert!(json["version_id"].as_str().unwrap().starts_with("sha256:"));
    assert!(
        json["system"]
            .as_str()
            .unwrap()
            .starts_with("<SYSTEM_INSTRUCTIONS>")
    );
    assert_eq!(json["layers"].as_array().unwrap().len(), 9);
    assert_eq!(json["layers"][0]["origin"], "builtin");
    assert_eq!(json["layers"][1]["layer"], "language");
    assert_eq!(json["layers"][1]["pack"]["source"], "bundled");
    let base_version = json["version_id"].clone();

    // `--pack`: 내장 팩을 혼용 없이 — 혼용 칸의 줄이 빠져 버전이 달라진다(D-76).
    let alone = json_of(&home.run(&[
        "prompt", "show", "--pack", "ko", "--mixed", "", "--layers", "--json",
    ]));
    assert_ne!(alone["version_id"], base_version);
    assert_eq!(alone["layers"][1]["pack"]["mixed"], serde_json::json!([]));
    assert!(!alone["system"].as_str().unwrap().contains("리액트 → React"));
    // `--mixed` 를 생략하면 설정의 혼용 언어(그 팩에 있는 것)라 지금 프롬프트와 같다.
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/ko");
    let same = json_of(&home.run(&["prompt", "show", "--pack", dir, "--json"]));
    assert_eq!(same["version_id"], base_version);

    let human = stdout(&home.run(&["prompt", "show", "--layers"]));
    assert!(human.contains("프롬프트 버전: sha256:"), "{human}");
    assert!(
        human.contains("| language | 언어 팩(앱 내장) | ko rev 1, 혼용 en, 규칙 줄 6개 |"),
        "{human}"
    );
    assert!(
        human.contains("| user_rules | 설정 DB `prompt_rules` | 없음 |"),
        "{human}"
    );

    let err = failed(&home.run(&["prompt", "show", "--profile", "ghost", "--json"]));
    assert!(err.contains("ghost"), "{err}");
}

// --- replay ---

#[tokio::test]
async fn replay_calls_the_llm_and_writes_only_the_runs_file() {
    let home = Home::new(2).await;
    let before = home.db_bytes();
    let (a, b) = (home.ids[0].to_string(), home.ids[1].to_string());
    let out = home.run(&["replay", &a, &b, "--json"]);
    let json = json_of(&out);
    assert!(
        stderr(&out).contains("예상 LLM 호출 2회"),
        "예상 호출 수는 표준 오류에: {}",
        stderr(&out)
    );
    assert_eq!(home.requests().await, 2);
    assert_eq!(json["run"]["kind"], "replay");
    assert_eq!(json["run"]["from"], "llm");
    assert_eq!(json["run"]["estimated_calls"], 2);
    let results = json["results"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0]["trace_id"], a.as_str());
    assert_eq!(results[0]["replay"]["outcome"], "llm");
    assert_eq!(results[0]["replay"]["provider"], "local");
    assert_eq!(results[0]["replay"]["text"], CLEANED);
    assert_eq!(results[0]["original"]["final_text"], CANARY);
    assert_eq!(results[0]["same_as_original"], false);

    // 결과 파일: 데이터 폴더 playground/runs/<실행 ID>-replay.jsonl, 첫 줄 실행 + 결과 두 줄 + 끝 줄.
    let file = PathBuf::from(json["run"]["file"].as_str().unwrap());
    let run_id = json["run"]["id"].as_str().unwrap();
    assert_eq!(
        file,
        home.data()
            .join("playground/runs")
            .join(format!("{run_id}-replay.jsonl"))
    );
    let lines: Vec<Value> = std::fs::read_to_string(&file)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0]["type"], "run");
    assert_eq!(lines[3]["type"], "end");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // 부작용 없음: 기록 DB·설정 DB 가 바이트 단위로 그대로다.
    assert_eq!(home.db_bytes(), before);

    // 사람용 출력.
    let human = stdout(&home.run(&["replay", &a]));
    assert!(human.contains(&format!("## {a}")), "{human}");
    assert!(human.contains("replay: "), "{human}");
    assert!(human.contains("원래와 다름"), "{human}");
}

#[tokio::test]
async fn failures_leave_stdout_empty() {
    let home = Home::new(1).await;
    let id = home.ids[0].to_string();

    let err = failed(&home.run(&[
        "compare",
        "--traces",
        &id,
        "--from",
        "stt",
        "--variant",
        home.variant("ok.yaml", "").to_str().unwrap(),
        "--json",
    ]));
    assert!(err.contains("replay --from stt"), "{err}");

    let ghost = UtteranceId::new().to_string();
    let err = failed(&home.run(&["replay", &ghost, "--json"]));
    assert!(err.contains(&ghost), "{err}");

    let err = failed(&home.run(&["replay", "not-a-ulid", "--json"]));
    assert!(err.contains("ULID"), "{err}");

    let err = failed(&home.run(&["replay", &id, "--llm", "ghost", "--json"]));
    assert!(err.contains("ghost"), "{err}");

    let bad = home.variant("bad.yaml", "rulez: x\n");
    let err = failed(&home.run(&[
        "compare",
        "--traces",
        &id,
        "--variant",
        bad.to_str().unwrap(),
        "--json",
    ]));
    assert!(err.contains("rulez"), "{err}");
    assert!(
        err.contains("bad.yaml:1:"),
        "변형 파일 오류에 줄이 붙는다: {err}"
    );

    let err = failed(&home.run(&[
        "compare",
        "--traces",
        &format!("{id},limit=3"),
        "--variant",
        bad.to_str().unwrap(),
        "--json",
    ]));
    assert!(err.contains("섞을 수 없습니다"), "{err}");

    // 설정 DB가 없는 데이터 폴더.
    let empty = home.sandbox.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let err = failed(&home.talkloft(&[
        "replay",
        &id,
        "--json",
        "--data-dir",
        empty.to_str().unwrap(),
    ]));
    assert!(err.contains("설정 DB가 없습니다"), "{err}");
    assert!(!empty.join("talkloft.db").exists());

    // 설정 DB 는 있고 기록 DB 가 없는 데이터 폴더: 이 명령의 플래그(`--data-dir`)를 안내한다(`--db` 는 `traces` 것).
    let no_history = home.sandbox.path().join("no-history");
    common::settings_db(&no_history, &[]);
    let err = failed(&home.talkloft(&[
        "replay",
        &id,
        "--json",
        "--data-dir",
        no_history.to_str().unwrap(),
    ]));
    assert!(err.contains("기록 DB"), "{err}");
    assert!(err.contains("--data-dir"), "{err}");
    assert!(!err.contains("--db"), "{err}");

    assert_eq!(home.requests().await, 0);
}

// --- compare ---

#[tokio::test]
async fn compare_runs_every_variant_on_every_trace() {
    let home = Home::new(2).await;
    let current = home.variant("current.yaml", "");
    let strict = home.variant(
        "strict.yaml",
        "name: keep-endings\nrules_add: [\"Never change sentence endings.\"]\nstyle: casual\n",
    );
    let json = json_of(&home.run(&[
        "compare",
        "--traces",
        "limit=5",
        "--variant",
        current.to_str().unwrap(),
        "--variant",
        strict.to_str().unwrap(),
        "--json",
    ]));
    assert_eq!(home.requests().await, 4);
    assert_eq!(json["run"]["kind"], "compare");
    let names: Vec<&str> = json["summary"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["variant"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["current", "keep-endings"]);
    assert_eq!(json["summary"][1]["runs"], 2);
    assert_eq!(json["results"].as_array().unwrap().len(), 4);
    // 사용자 층을 바꾼 변형은 프롬프트 버전이 다르다.
    assert_ne!(
        json["results"][0]["replay"]["prompt_version_id"],
        json["results"][1]["replay"]["prompt_version_id"]
    );
    assert!(
        json["run"]["file"]
            .as_str()
            .unwrap()
            .ends_with("-compare.jsonl")
    );
}

/// 예상 호출 수가 100회를 넘으면 `--yes` 없이는 한 번도 부르지 않고 거부한다. 정확히 100회는 돈다.
#[tokio::test]
async fn more_than_100_calls_need_yes() {
    let home = Home::new(101).await;
    let current = home.variant("current.yaml", "");
    let compare = |extra: &[&str]| {
        let mut args = vec![
            "compare",
            "--traces",
            "limit=200",
            "--variant",
            current.to_str().unwrap(),
            "--json",
        ];
        args.extend_from_slice(extra);
        home.run(&args)
    };
    let err = failed(&compare(&[]));
    assert!(err.contains("101회"), "{err}");
    assert!(err.contains("--yes"), "{err}");
    assert_eq!(home.requests().await, 0);
    assert!(
        !home.data().join("playground").exists(),
        "실행하지 않았으면 기록도 없다"
    );

    let hundred = json_of(&home.run(&[
        "compare",
        "--traces",
        "limit=100",
        "--variant",
        current.to_str().unwrap(),
        "--json",
    ]));
    assert_eq!(hundred["run"]["estimated_calls"], 100);
    assert_eq!(home.requests().await, 100);

    let json = json_of(&compare(&["--yes"]));
    assert_eq!(json["results"].as_array().unwrap().len(), 101);
    assert_eq!(home.requests().await, 201);
}

/// 카나리아: 받아쓴 내용·LLM 응답은 표준 출력과 결과 파일에만 있고 로그(파일·`-v` 표준 오류)에는 없다(D-24).
#[tokio::test]
async fn logs_carry_ids_and_counts_but_no_content() {
    let home = Home::new(1).await;
    let id = home.ids[0].to_string();
    let data = home.data();
    let out = home
        .sandbox
        .command()
        .env("TALKLOFT_LOG", "debug")
        .args([
            "-v",
            "replay",
            &id,
            "--instructions",
            "카나리아7f3a 지시문",
            "--json",
            "--data-dir",
            data.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let json = json_of(&out);
    assert!(stdout(&out).contains("카나리아7f3a"));
    let file = json["run"]["file"].as_str().unwrap();
    assert!(
        std::fs::read_to_string(file)
            .unwrap()
            .contains("카나리아7f3a")
    );

    let err = stderr(&out);
    assert!(
        err.contains("playground run started"),
        "로그가 실제로 걸렸어야 한다: {err}"
    );
    assert!(err.contains(&id), "로그는 발화 ID 를 싣는다: {err}");
    assert!(!err.contains("카나리아7f3a"), "{err}");
    let logs = log_text(&data.join("logs"));
    assert!(logs.contains("playground run started"), "{logs}");
    assert!(!logs.contains("카나리아7f3a"), "{logs}");
}

fn log_text(dir: &Path) -> String {
    let mut all = String::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        all.push_str(&std::fs::read_to_string(entry.unwrap().path()).unwrap_or_default());
    }
    all
}

// --- replay --from stt (최근 오디오 보관, D-17) ---

/// 원격 STT 가 받아쓴 것(가짜 서버의 응답).
/// 사전 용어가 없는 문장이라 정리 결과(`CLEANED`)가 출력 검사를 지난다.
const HEARD: &str = "음 그 배포 스크립트에서 의존성 배열을 빼먹으면 어떻게 되나요 카나리아7f3a";

/// 데이터 폴더: 원격 STT 만(`remote_only`, 가짜 서버)·Earshot VAD 설정, 발화 둘(하나만 보관 오디오가 있다).
async fn kept_audio_home() -> (Home, Vec<f32>) {
    let home = Home::new(2).await;
    Mock::given(method("POST"))
        .and(path("/v1/audio/transcriptions"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "text": HEARD })),
        )
        .mount(&home.server)
        .await;
    common::settings_db(
        &home.data(),
        &[
            ("vad.backend", Value::from("earshot")),
            (
                "stt.providers.rstt",
                serde_json::json!({
                    "type": "openai_compatible",
                    "base_url": format!("{}/v1", home.server.uri()),
                    "model": "fake-stt",
                }),
            ),
            ("stt.remote", Value::from("rstt")),
            ("stt.mode", Value::from("remote_only")),
        ],
    );
    // Earshot 은 순수 톤을 말소리로 본다(audio `backend_tests`). 앞뒤 무음 0.5초, 톤 1.5초.
    let mut pcm = vec![0.0f32; 8_000];
    pcm.extend((0..24_000).map(|i| 0.5 * (i as f32 * 0.17).sin()));
    pcm.extend(vec![0.0f32; 8_000]);
    let kept = talkloft_runtime::recent_audio::RecentAudio::in_data_dir(&home.data());
    let on = talkloft_config::config_file::KeepRecentAudio {
        enabled: true,
        count: 20,
        hours: 24,
    };
    let audio_path = kept.keep(&on, home.ids[0], &pcm).unwrap().unwrap();
    let conn = rusqlite::Connection::open(home.data().join("talkloft.db")).unwrap();
    conn.execute(
        "UPDATE utterance SET audio_path = ?1 WHERE id = ?2",
        rusqlite::params![audio_path, home.ids[0].to_string()],
    )
    .unwrap();
    drop(conn);
    (home, pcm)
}

async fn requests_to(home: &Home, endpoint: &str) -> usize {
    home.server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == endpoint)
        .count()
}

#[tokio::test]
async fn replay_from_stt_sends_the_kept_audio_to_stt() {
    let (home, _) = kept_audio_home().await;
    let before = home.db_bytes();
    let (a, b) = (home.ids[0].to_string(), home.ids[1].to_string());

    let out = home.run(&["replay", &a, &b, "--from", "stt", "--json"]);
    let json = json_of(&out);

    assert_eq!(requests_to(&home, "/v1/audio/transcriptions").await, 1);
    assert_eq!(requests_to(&home, "/v1/chat/completions").await, 1);
    assert_eq!(json["run"]["from"], "stt");
    let kept = &json["results"][0];
    assert_eq!(kept["trace_id"], a.as_str());
    assert_eq!(kept["stt"]["text"], HEARD);
    assert_eq!(kept["stt"]["status"], "complete");
    assert_eq!(kept["stt"]["chunks"].as_array().unwrap().len(), 1);
    assert_eq!(kept["stt"]["provider"], "rstt");
    assert_eq!(kept["original"]["raw_text"], INPUT);
    assert_eq!(kept["input"], HEARD);
    assert_eq!(kept["replay"]["outcome"], "llm", "{}", kept["replay"]);
    assert_eq!(kept["replay"]["text"], CLEANED);
    // 보관 오디오가 없는 발화는 건너뛰고 알린다.
    let missing = &json["results"][1];
    assert_eq!(missing["trace_id"], b.as_str());
    assert_eq!(missing["replay"]["outcome"], "skipped");
    assert_eq!(missing["replay"]["reason"], "no_audio");
    assert!(
        stderr(&out).contains("보관된 오디오가 없는 트레이스 1개"),
        "{}",
        stderr(&out)
    );
    // 부작용 없음: 기록 DB·설정 DB 가 그대로다.
    assert_eq!(home.db_bytes(), before);

    // 사람용 출력.
    let human = stdout(&home.run(&["replay", &a, "--from", "stt"]));
    assert!(human.contains(&format!("원래 STT: {INPUT}")), "{human}");
    assert!(
        human.contains(&format!("replay STT: {HEARD} [fake-stt, complete, 조각 1]")),
        "{human}"
    );
}

#[tokio::test]
async fn purge_audio_removes_the_kept_audio() {
    let (home, _) = kept_audio_home().await;
    let db = home.data().join("talkloft.db");
    let recent = home.data().join("audio/recent");
    assert_eq!(std::fs::read_dir(&recent).unwrap().count(), 1);

    let json = json_of(&home.talkloft(&[
        "traces",
        "purge-audio",
        "--db",
        db.to_str().unwrap(),
        "--json",
    ]));

    assert_eq!(json["removed"], 1);
    assert_eq!(std::fs::read_dir(&recent).unwrap().count(), 0);
    // 지운 뒤에는 STT 를 부르지 않고 건너뛴다.
    let a = home.ids[0].to_string();
    let json = json_of(&home.run(&["replay", &a, "--from", "stt", "--json"]));
    assert_eq!(json["results"][0]["replay"]["reason"], "no_audio");
    assert_eq!(requests_to(&home, "/v1/audio/transcriptions").await, 0);
}
