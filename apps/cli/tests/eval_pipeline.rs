//! `talkloft eval` 을 오디오부터 실행 파일로 돌리는 시험.
//!
//! 실제 STT 모델 없이 끝까지 돌리려고 STT 캐시를 미리 채운다: 설정의 STT 모델은 모델이 아닌 빈 파일이라,
//! 실행 파일이 STT 를 올리려 하면 실패한다. 그래서 성공하면 STT 를 한 번도 부르지 않았다는 뜻이다. LLM 은
//! 가짜 OpenAI 호환 서버(wiremock)다. 실제 모델로 도는 시험은 맨 아래 `#[ignore]` 다.

mod common;

use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::Arc;

use common::Sandbox;
use talkloft_config::Platform;
use talkloft_core::{ChunkTrace, Sensitive, SttProvenance, Transcript, TranscriptStatus};
use talkloft_eval::{SttCache, SttCacheKey, SttModelKey, VadKey, read_wav};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const MANIFEST: &str = "\
version: 1
items:
  - id: code-001
    category: ai_coding_question
    profile: ai_coding
    split: dev
    audio: { builtin: code-001.builtin.wav, usb: code-001.usb.wav }
    verbatim: 음 React에서 useEffect 의존성 배열 어 빼먹으면 어떻게 돼
    expected: React에서 useEffect 의존성 배열을 빼먹으면 어떻게 돼?
    terms: [React, useEffect]
    keep_korean: []
";

/// 캐시에 넣는 STT 결과. 로그·진행 안내에 나오면 안 되는 내용이라 눈에 띄는 낱말을 섞는다.
const STT_TEXT: &str = "음 리액트에서 유즈 이펙트 의존성 배열 어 빼먹으면 어떻게 돼 카나리아";
const LLM_TEXT: &str = "React에서 useEffect 의존성 배열을 빼먹으면 어떻게 돼? 카나리아";

struct Fixture {
    dir: tempfile::TempDir,
    sandbox: Sandbox,
    model: PathBuf,
}

impl Fixture {
    /// 작업 폴더: manifest.yaml, audio/code-001.builtin.wav(USB 녹음은 없음), config/(earshot VAD, STT 는
    /// `model_path` 의 빈 파일, LLM 체인은 `local` 하나).
    fn new(llm_base_url: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("manifest.yaml"), MANIFEST).unwrap();
        std::fs::create_dir(root.join("audio")).unwrap();
        write_wav(&root.join("audio/code-001.builtin.wav"), 2.0);
        let model = root.join("not-a-model.gguf");
        std::fs::write(&model, b"not a gguf").unwrap();

        // 내보낸 설정을 고쳐 실험하는 폴더(`--config-dir`). 그 OS 기본 YAML 세 몫에서 시작한다.
        let config = root.join("config");
        std::fs::create_dir(&config).unwrap();
        for kind in talkloft_config::defaults::DEFAULT_FILES {
            let text = talkloft_config::defaults::default_text(kind, Platform::current()).unwrap();
            std::fs::write(config.join(kind.file_name()), text.as_ref()).unwrap();
        }
        let path = config.join("config.yaml");
        let text = std::fs::read_to_string(&path).unwrap();
        let text = replace_once(&text, "backend: silero", "backend: earshot");
        let text = replace_once(
            &text,
            "model: qwen3-asr-1.7b           # 모델 카탈로그 ID. 기본 모델 (D-44)\n      quant: q8_0\n",
            &format!("model_path: {}\n", serde_json::to_string(&model).unwrap()),
        );
        // 키체인을 읽는 제공자가 체인에 없게 한다(시험이 사람의 키체인을 건드리지 않게).
        let text = replace_once(&text, "chain: [anthropic-fast, local]", "chain: [local]");
        let text = replace_once(&text, "http://localhost:11434/v1", llm_base_url);
        std::fs::write(&path, text).unwrap();
        Self {
            dir,
            sandbox: Sandbox::new(),
            model,
        }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn talkloft(&self, extra: &[&str]) -> Output {
        self.talkloft_env(extra, &[])
    }

    fn talkloft_env(&self, extra: &[&str], envs: &[(&str, &str)]) -> Output {
        let mut args = vec![
            "eval",
            "--manifest",
            "manifest.yaml",
            "--audio-dir",
            "audio",
            "--config-dir",
            "config",
            "--results-dir",
            "results",
            "--cache-dir",
            "cache",
        ];
        args.extend_from_slice(extra);
        self.talkloft_in(self.root(), &args, envs)
    }

    /// 작업 폴더와 인자를 모두 정해 돌린다.
    fn talkloft_in(&self, cwd: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
        let mut command = self.sandbox.command();
        command
            .current_dir(cwd)
            .env_remove("TALKLOFT_EVAL_AUDIO")
            .args(args);
        for (key, value) in envs {
            command.env(key, value);
        }
        command.output().unwrap()
    }

    /// CLI 가 이 설정으로 만들 캐시 키(`CliEnv::stt_model_key`·`vad_key` 와 `Assembly::stt_settings`).
    fn cache_key(&self) -> SttCacheKey {
        let audio = read_wav(&self.root().join("audio/code-001.builtin.wav")).unwrap();
        let meta = std::fs::metadata(&self.model).unwrap();
        let mtime = meta
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        // `file_fingerprint` 와 같은 꼴: 크기·수정 시각(나노초)과 Unix 의 ctime·inode. Unix 밖에서는 덧붙이지 않아
        // `mut` 이 쓰이지 않는다.
        #[allow(unused_mut)]
        let mut fingerprint = format!("size:{},mtime:{}", meta.len(), mtime.as_nanos());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            fingerprint.push_str(&format!(
                ",ctime:{}.{:09},ino:{}",
                meta.ctime(),
                meta.ctime_nsec(),
                meta.ino()
            ));
        }
        SttCacheKey::new(
            audio.sha256,
            SttModelKey {
                model: self.model.display().to_string(),
                quant: None,
                fingerprint: Some(fingerprint),
                engine: Some(format!(
                    "transcribe-cpp {} ({})",
                    transcribe_cpp::compiled_version(),
                    transcribe_cpp::version_commit()
                )),
            },
            VadKey {
                backend: "earshot".into(),
                pause_ms: 400,
                max_chunk_ms: 12_000,
                silero_model: None,
            },
            Some("ko".into()),
            vec![
                "React".into(),
                "useEffect".into(),
                "Kubernetes".into(),
                "talkloft".into(),
            ],
        )
    }

    fn fill_cache(&self) {
        let transcript = Transcript {
            text: Sensitive::from(STT_TEXT),
            chunks: vec![ChunkTrace {
                start_ms: 0,
                end_ms: 2_000,
                context_prompt: None,
                text: Sensitive::from(STT_TEXT),
                stt_ms: 420,
                provider: "local".into(),
                model: "fake".into(),
            }],
            status: TranscriptStatus::Complete,
            provider: Some("local".into()),
            model: Some("fake".into()),
            language: Some("ko".into()),
            // 설정의 `device: auto` 는 GPU·CPU 항목을 모두 찾는다.
            provenance: SttProvenance {
                device: Some("cpu".into()),
                ..SttProvenance::default()
            },
            vocabulary: Vec::new(),
            failed_attempts: Vec::new(),
            vocabulary_echo_chunks: 0,
            context_echo_chunks: 0,
            weak_chunks: Vec::new(),
        };
        let cache = SttCache::new(&self.root().join("cache"));
        assert!(cache.put(&self.cache_key(), &transcript, 2_000).unwrap());
    }
}

fn replace_once(text: &str, from: &str, to: &str) -> String {
    assert!(
        text.contains(from),
        "default config changed: {from:?} not found"
    );
    text.replacen(from, to, 1)
}

fn write_wav(path: &Path, seconds: f32) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    let samples = (16_000.0 * seconds) as usize;
    for n in 0..samples {
        let t = n as f32 / 16_000.0;
        let s = (t * 220.0 * std::f32::consts::TAU).sin() * 8_000.0;
        writer.write_sample(s as i16).unwrap();
    }
    writer.finalize().unwrap();
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

fn llm_reply() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "chatcmpl-1",
            "object": "chat.completion",
            "model": "fake-llm",
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": LLM_TEXT },
                "finish_reason": "stop"
            }],
            "usage": { "prompt_tokens": 50, "completion_tokens": 20 }
    }))
}

async fn llm_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(llm_reply())
        .mount(&server)
        .await;
    server
}

/// LLM 을 부르는 순간(= 실행 도중) 설정 파일을 고치는 가짜 서버. 사람이 실시간 실행 중에 다음 실험을 위해
/// 설정을 고치는 상황이다.
struct EditConfigDuringRun(PathBuf);

impl wiremock::Respond for EditConfigDuringRun {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        let mut text = std::fs::read_to_string(&self.0).unwrap();
        text.push_str("# 실행 중에 고친 설정\n");
        std::fs::write(&self.0, text).unwrap();
        llm_reply()
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn fast_run_scores_llm_stage_from_cached_stt() {
    let server = llm_server().await;
    let fixture = Arc::new(Fixture::new(&format!("{}/v1", server.uri())));
    fixture.fill_cache();

    let f = Arc::clone(&fixture);
    let out = blocking(move || f.talkloft(&["--run-id", "r1", "--json"])).await;

    let err = stderr(&out);
    assert!(out.status.success(), "{err}");
    // --json 이면 표준 출력은 JSON 값 하나뿐이다(규칙 13).
    let value: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(value["run"]["mode"], "fast");
    assert_eq!(value["run"]["pipeline"]["cache_hits"], 1);
    assert_eq!(value["run"]["pipeline"]["stt"]["ai_coding"], "local");
    assert_eq!(value["run"]["pipeline"]["llm"]["ai_coding"][0], "local");
    assert_eq!(value["run"]["pipeline"]["vad"]["backend"], "earshot");
    // USB 녹음은 매니페스트에만 있고 폴더에 없다 — 기본(--mic builtin)이라 채점 대상도 아니다.
    assert_eq!(value["run"]["missing"], serde_json::json!([]));
    let metrics = &value["summary"]["mics"]["builtin"]["metrics"];
    assert_eq!(metrics["items"], 1);
    assert_eq!(metrics["term_accuracy"]["stt"]["hits"], 0);
    assert_eq!(metrics["term_accuracy"]["replaced"]["hits"], 2);
    assert_eq!(metrics["term_accuracy"]["final"]["hits"], 2);
    assert_eq!(metrics["fallback"]["items"], 1);
    assert_eq!(metrics["fallback"]["hits"], 0);
    assert_eq!(metrics["llm_ms"]["items"], 1);
    assert_eq!(metrics["guard_flagged"]["items"], 1);
    assert!(
        metrics["tail_latency_ms"].is_null(),
        "fast 는 꼬리 지연이 없다"
    );

    // STT 를 올리지 않았다(올렸으면 빈 모델 파일이라 실패했다). LLM 은 한 번 불렸다.
    assert!(!err.contains("올립니다"), "{err}");
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    // 받아쓴 내용은 진행 안내에 나오지 않는다.
    assert!(!err.contains("카나리아"), "{err}");
    assert!(!err.contains("리액트"), "{err}");

    let run_dir = fixture.root().join("results/r1");
    let items = std::fs::read_to_string(run_dir.join("items.jsonl")).unwrap();
    let item: serde_json::Value = serde_json::from_str(items.lines().next().unwrap()).unwrap();
    assert_eq!(item["texts"]["stt"], STT_TEXT);
    assert_eq!(
        item["texts"]["replaced"],
        "음 React에서 useEffect 의존성 배열 어 빼먹으면 어떻게 돼 카나리아"
    );
    assert_eq!(item["texts"]["final"], LLM_TEXT);
    assert_eq!(item["fallback"], false);
    assert_eq!(item["run"]["stt"]["cached"], true);
    assert_eq!(item["run"]["stt"]["chunks"][0]["stt_ms"], 420);
    assert_eq!(item["run"]["llm"]["outcome"], "provider");
    assert_eq!(item["run"]["llm"]["provider"], "local");
    assert_eq!(item["run"]["llm"]["model"], "fake-llm");
    assert_eq!(item["run"]["llm"]["output_tokens"], 20);
    assert_eq!(item["run"]["llm"]["guard"][0]["passed"], true);

    let summary = std::fs::read_to_string(run_dir.join("summary.md")).unwrap();
    assert!(summary.contains("- 모드: fast"), "{summary}");
    assert!(
        summary.contains("- STT 캐시: cache (적중 1개)"),
        "{summary}"
    );
    assert!(summary.contains("| LLM 지연 p50 |"), "{summary}");
    assert!(
        summary.contains(
            "- 출력 검사 기준(앱 내장값): 길이 비율 minimal 0.5..2, casual 0.4..2, polished 0.4..2, 사전 용어 손실 0.3 초과면 실패\n"
        ),
        "{summary}"
    );
    assert!(!summary.contains("카나리아"), "{summary}");
    let snapshot = std::fs::read_to_string(run_dir.join("config.snapshot.yaml")).unwrap();
    assert!(snapshot.contains("backend: earshot"), "{snapshot}");
    assert!(snapshot.contains("chain: [local]"), "{snapshot}");
}

#[tokio::test(flavor = "multi_thread")]
async fn results_and_cache_default_to_the_manifest_folder() {
    let server = llm_server().await;
    let fixture = Arc::new(Fixture::new(&format!("{}/v1", server.uri())));
    // 캐시는 매니페스트 옆 `cache/` 에 있다. 다른 폴더에서 경로만 주고 돌린다.
    fixture.fill_cache();
    let elsewhere = fixture.root().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();

    let f = Arc::clone(&fixture);
    let cwd = elsewhere.clone();
    let out = blocking(move || {
        let root = f.root();
        let path = |p: &str| root.join(p).display().to_string();
        let (manifest, audio, config) = (path("manifest.yaml"), path("audio"), path("config"));
        f.talkloft_in(
            &cwd,
            &[
                "eval",
                "--manifest",
                &manifest,
                "--audio-dir",
                &audio,
                "--config-dir",
                &config,
                "--run-id",
                "dflt",
                "--json",
            ],
            &[],
        )
    })
    .await;

    assert!(out.status.success(), "{}", stderr(&out));
    let value: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(value["run"]["pipeline"]["cache_hits"], 1);
    assert!(fixture.root().join("results/dflt/items.jsonl").is_file());
    // 결과 폴더는 스스로 안을 가린다(루트 .gitignore 가 가리지 않는 자리에 생겨도 git 이 보지 않는다).
    assert_eq!(
        std::fs::read_to_string(fixture.root().join("results/.gitignore")).unwrap(),
        "*\n"
    );
    // 작업 폴더에는 아무것도 생기지 않는다(받아쓴 텍스트가 든 결과·캐시가 .gitignore 밖에 흩어지지 않는다).
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

/// 데이터 폴더의 CLI 로그에 받아쓴 내용·정답·LLM 응답이 없다(logging.md 「구현 규칙」 누출 시험). 가장 자세한
/// 수준(`trace`)으로 돌려 사전 치환·LLM 체인·HTTP 클라이언트의 로그 자리를 지나게 한다. STT 는 캐시에서 꺼내므로
/// STT 전사 자리(엔진 워커·runtime 의 STT 체인)는 지나지 않는다 — 실제 모델 없이 도는 시험의 한계다. core 의
/// 녹음 세션·STT 체인은 core 의 `canary_never_reaches_logs_or_debug_output` 이 가짜 STT 로 본다. 엔진 워커의 로그는
/// 이 시험이 보지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn eval_logs_in_the_data_folder_carry_no_content() {
    let server = llm_server().await;
    let fixture = Arc::new(Fixture::new(&format!("{}/v1", server.uri())));
    fixture.fill_cache();
    // CLI 는 데이터 폴더가 이미 있을 때만 파일 로그를 건다.
    let data_dir = fixture.sandbox.data_dir();
    std::fs::create_dir_all(&data_dir).unwrap();

    let f = Arc::clone(&fixture);
    let out =
        blocking(move || f.talkloft_env(&["--run-id", "canary"], &[("TALKLOFT_LOG", "trace")]))
            .await;
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(server.received_requests().await.unwrap().len(), 1);

    let logs = data_dir.join("logs");
    let mut text = String::new();
    for entry in std::fs::read_dir(&logs).unwrap() {
        text.push_str(&std::fs::read_to_string(entry.unwrap().path()).unwrap());
    }
    // 로그가 실제로 모였는지 먼저 본다 — 빈 로그는 무엇이든 통과한다. 사전 치환·LLM 체인 줄이 있으면 발화가
    // 내용을 다루는 자리(core 의 trace)를 끝까지 지났다.
    assert!(text.contains("dictionary applied"), "{text}");
    assert!(text.contains("llm chain finished"), "{text}");
    for canary in ["카나리아", "리액트", "의존성", "빼먹으면"] {
        assert!(!text.contains(canary), "{canary}: {text}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn snapshot_keeps_the_config_the_run_started_with() {
    let server = MockServer::start().await;
    let fixture = Arc::new(Fixture::new(&format!("{}/v1", server.uri())));
    let config = fixture.root().join("config/config.yaml");
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(EditConfigDuringRun(config.clone()))
        .mount(&server)
        .await;
    fixture.fill_cache();

    let f = Arc::clone(&fixture);
    let out = blocking(move || f.talkloft(&["--run-id", "snap"])).await;

    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        std::fs::read_to_string(&config)
            .unwrap()
            .contains("실행 중에 고친 설정")
    );
    let snapshot =
        std::fs::read_to_string(fixture.root().join("results/snap/config.snapshot.yaml")).unwrap();
    assert!(!snapshot.contains("실행 중에 고친 설정"), "{snapshot}");
    assert!(snapshot.contains("backend: earshot"), "{snapshot}");
}

#[tokio::test(flavor = "multi_thread")]
async fn llm_override_and_vad_override_change_the_run() {
    let server = llm_server().await;
    let fixture = Arc::new(Fixture::new(&format!("{}/v1", server.uri())));
    fixture.fill_cache();

    // 쉼 길이를 바꾸면 캐시 키가 달라져 STT 를 다시 돌려야 한다 — 빈 모델이라 올리다 실패한다.
    let f = Arc::clone(&fixture);
    let out =
        blocking(move || f.talkloft(&["--run-id", "r2", "--vad-pause-ms", "300", "--json"])).await;
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty(), "{}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("STT 제공자 `local`를 불러옵니다"), "{err}");
    assert!(!fixture.root().join("results/r2").exists());

    // LLM 을 이름으로 고르면 그 제공자 하나 + raw 다. 설정에 없는 이름은 돌리기 전에 오류다.
    let f = Arc::clone(&fixture);
    let out = blocking(move || f.talkloft(&["--run-id", "r3", "--llm", "nope"])).await;
    assert!(!out.status.success());
    assert!(stderr(&out).contains("nope"), "{}", stderr(&out));
    assert_eq!(server.received_requests().await.unwrap().len(), 0);
}

/// 출력 검사 기준값을 명령줄로 바꾸면 그 기준으로 LLM 응답을 검사하고, 쓴 값이 실행 기록 세 곳(`items.jsonl` 의
/// 검사 보고서, `summary.md` 머리, `config.snapshot.yaml`)에 남는다. LLM 단계 뒤의 일이라 STT 캐시는 그대로 적중한다.
#[tokio::test(flavor = "multi_thread")]
async fn guard_overrides_change_the_check_and_are_recorded() {
    let server = llm_server().await;
    let fixture = Arc::new(Fixture::new(&format!("{}/v1", server.uri())));
    fixture.fill_cache();

    // 기본 기준이면 통과하는 응답(`fast_run_scores_llm_stage_from_cached_stt`)을, 어느 스타일이든 길이 비율이 3 이상이어야
    // 하는 기준으로 걸리게 한다.
    let f = Arc::clone(&fixture);
    let out = blocking(move || {
        f.talkloft(&[
            "--run-id",
            "g1",
            "--json",
            "--guard-minimal",
            "3..4",
            "--guard-casual",
            "3..4",
            "--guard-polished",
            "3..4",
            "--guard-max-term-loss",
            "0.25",
        ])
    })
    .await;
    let err = stderr(&out);
    assert!(out.status.success(), "{err}");
    let value: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        value["run"]["pipeline"]["cache_hits"], 1,
        "STT 캐시 키는 그대로다"
    );
    let guard = &value["run"]["pipeline"]["guard"];
    assert_eq!(
        guard["casual"],
        serde_json::json!({ "min": 3.0, "max": 4.0 })
    );
    assert_eq!(guard["max_term_loss"], 0.25);
    assert!(guard.get("min_term_chars").is_none(), "D-45 로 없앤 칸이다");

    let run_dir = fixture.root().join("results/g1");
    let items = std::fs::read_to_string(run_dir.join("items.jsonl")).unwrap();
    let item: serde_json::Value = serde_json::from_str(items.lines().next().unwrap()).unwrap();
    assert_eq!(item["fallback"], true);
    assert_eq!(item["run"]["llm"]["outcome"], "raw");
    let report = &item["run"]["llm"]["guard"][0];
    assert_eq!(report["passed"], false);
    assert_eq!(report["failure"], "length_ratio");
    assert_eq!(
        report["length_range"],
        serde_json::json!({ "min": 3.0, "max": 4.0 })
    );
    assert_eq!(report["max_term_loss"], 0.25);
    assert_eq!(server.received_requests().await.unwrap().len(), 1);

    let summary = std::fs::read_to_string(run_dir.join("summary.md")).unwrap();
    assert!(
        summary.contains(
            "- 출력 검사 기준(명령줄로 바꿈): 길이 비율 minimal 3..4, casual 3..4, polished 3..4, 사전 용어 손실 0.25 초과면 실패\n"
        ),
        "{summary}"
    );
    let snapshot = std::fs::read_to_string(run_dir.join("config.snapshot.yaml")).unwrap();
    assert!(
        snapshot.contains(
            "guard: { minimal: [3, 4], casual: [3, 4], polished: [3, 4], max_term_loss: 0.25 }"
        ),
        "{snapshot}"
    );

    // 범위가 거꾸로면 돌리기 전에 인자 오류다.
    let f = Arc::clone(&fixture);
    let out = blocking(move || f.talkloft(&["--run-id", "g2", "--guard-casual", "1.4..0.4"])).await;
    assert!(!out.status.success());
    assert!(stderr(&out).contains("--guard-casual"), "{}", stderr(&out));
    assert!(!fixture.root().join("results/g2").exists());

    // `--guard-min-term-chars` 는 D-45 로 없앴다. 주면 돌리기 전에 인자 오류다.
    let f = Arc::clone(&fixture);
    let out =
        blocking(move || f.talkloft(&["--run-id", "g3", "--guard-min-term-chars", "3"])).await;
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("--guard-min-term-chars"),
        "{}",
        stderr(&out)
    );
    assert!(!fixture.root().join("results/g3").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn realtime_does_not_read_the_stt_cache() {
    let server = llm_server().await;
    let fixture = Arc::new(Fixture::new(&format!("{}/v1", server.uri())));
    fixture.fill_cache();

    let f = Arc::clone(&fixture);
    let out = blocking(move || f.talkloft(&["--run-id", "rt", "--realtime", "--json"])).await;

    // 실시간 모드는 STT 지연을 재므로 캐시가 있어도 STT 를 올린다. 이 설정의 모델은 빈 파일이라 실패한다.
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty(), "{}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("realtime"), "{err}");
    assert!(err.contains("STT 제공자 `local`"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_catalog_model_fails_before_running() {
    let server = llm_server().await;
    let fixture = Fixture::new(&format!("{}/v1", server.uri()));
    let path = fixture.root().join("config/config.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    let model_line = format!(
        "model_path: {}\n",
        serde_json::to_string(&fixture.model).unwrap()
    );
    std::fs::write(
        &path,
        replace_once(&text, &model_line, "model: whisper-small\n"),
    )
    .unwrap();

    let out = fixture.talkloft(&["--run-id", "nm", "--json"]);

    assert!(!out.status.success());
    assert!(stdout(&out).is_empty());
    let err = stderr(&out);
    assert!(
        err.contains("talkloft models download whisper-small"),
        "{err}"
    );
    assert!(!fixture.root().join("results/nm").exists());
}

#[test]
fn unknown_profile_in_manifest_is_reported() {
    let fixture = Fixture::new("http://127.0.0.1:9/v1");
    std::fs::write(
        fixture.root().join("manifest.yaml"),
        MANIFEST.replace("profile: ai_coding", "profile: no_such_profile"),
    )
    .unwrap();

    let out = fixture.talkloft(&["--run-id", "np"]);

    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("no_such_profile"), "{err}");
    assert!(
        err.contains("ai_coding"),
        "있는 프로필을 함께 알린다: {err}"
    );
}

#[test]
fn wrong_audio_format_is_refused_before_running() {
    let fixture = Fixture::new("http://127.0.0.1:9/v1");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 44_100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer =
        hound::WavWriter::create(fixture.root().join("audio/code-001.builtin.wav"), spec).unwrap();
    writer.write_sample(0i16).unwrap();
    writer.write_sample(0i16).unwrap();
    writer.finalize().unwrap();

    let out = fixture.talkloft(&["--run-id", "fmt"]);

    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("code-001.builtin.wav"), "{err}");
    assert!(err.contains("16 kHz"), "{err}");
}

/// 실제 모델로 일괄·실시간을 한 번씩 돈다. 받은 whisper-small 과 16 kHz 모노 WAV 가 있어야 한다:
///
/// ```sh
/// TALKLOFT_REAL_MODEL_DIR="$HOME/Library/Application Support/talkloft/data/models" \
/// TALKLOFT_REAL_AUDIO=/path/to/ko-short.wav \
///   cargo test -p talkloft --test eval_pipeline -- --ignored --nocapture
/// ```
#[test]
#[ignore = "실제 whisper-small 모델과 예제 음성이 있어야 한다"]
fn real_model_fast_and_realtime() {
    let models = PathBuf::from(
        std::env::var_os("TALKLOFT_REAL_MODEL_DIR").expect("TALKLOFT_REAL_MODEL_DIR"),
    );
    let audio =
        PathBuf::from(std::env::var_os("TALKLOFT_REAL_AUDIO").expect("TALKLOFT_REAL_AUDIO"));
    let fixture = Fixture::new("http://127.0.0.1:9/v1");
    std::fs::copy(&audio, fixture.root().join("audio/code-001.builtin.wav")).unwrap();
    // 샌드박스의 데이터 폴더에 받은 모델을 링크한다(검증 기록은 복사).
    let data_models = fixture.sandbox.data_dir().join("models/whisper-small");
    std::fs::create_dir_all(&data_models).unwrap();
    for entry in std::fs::read_dir(models.join("whisper-small")).unwrap() {
        let entry = entry.unwrap();
        let target = data_models.join(entry.file_name());
        if entry.path().extension().is_some_and(|e| e == "gguf") {
            #[cfg(unix)]
            std::os::unix::fs::symlink(entry.path(), &target).unwrap();
            #[cfg(windows)]
            std::fs::copy(entry.path(), &target).unwrap();
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
    let path = fixture.root().join("config/config.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    let model_line = format!(
        "model_path: {}\n",
        serde_json::to_string(&fixture.model).unwrap()
    );
    let text = replace_once(&text, &model_line, "model: whisper-small\n");
    // LLM 은 없는 주소다: 체인이 실패해 raw 로 끝나는 경로를 함께 본다.
    std::fs::write(&path, text).unwrap();

    for (run_id, extra) in [("fast", &[][..]), ("realtime", &["--realtime"])] {
        let mut args = vec!["--run-id", run_id, "--json"];
        args.extend_from_slice(extra);
        let started = std::time::Instant::now();
        let out = fixture.talkloft(&args);
        let err = stderr(&out);
        eprintln!("--- {run_id} ({:?})\n{err}", started.elapsed());
        assert!(out.status.success(), "{err}");
        let value: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
        eprintln!(
            "{}",
            serde_json::to_string_pretty(&value["summary"]["mics"]["builtin"]["metrics"]).unwrap()
        );
        let items =
            std::fs::read_to_string(fixture.root().join(format!("results/{run_id}/items.jsonl")))
                .unwrap();
        let item: serde_json::Value = serde_json::from_str(items.lines().next().unwrap()).unwrap();
        eprintln!("{}", serde_json::to_string_pretty(&item).unwrap());
        assert!(item["texts"]["stt"].as_str().is_some_and(|t| !t.is_empty()));
        if run_id == "realtime" {
            assert!(item["tail_latency_ms"].is_u64());
        }
    }
}

/// `--config-dir` 없이 돌면 데이터 폴더의 설정 DB를 읽기 전용으로 읽는다. 스냅숏은 실제로 쓴 값(앱 기본값까지 채운
/// 몫별 YAML)이고, `--config-dir` 으로 돈 실행은 설정 DB를 바꾸지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn without_config_dir_the_settings_db_is_read_and_left_untouched() {
    use talkloft_config::settings::{ImportMode, ImportOptions, import, read_import_files};
    use talkloft_runtime::settings::{Edit, SettingsDb};

    let server = llm_server().await;
    let fixture = Arc::new(Fixture::new(&format!("{}/v1", server.uri())));
    fixture.fill_cache();
    // 앱이 만든 설정 DB에 fixture 의 설정 폴더를 가져온 상태.
    let data_dir = fixture.sandbox.data_dir();
    common::settings_db(&data_dir, &[]);
    let db_path = talkloft_store::SettingsStore::path_in(&data_dir);
    {
        let platform = Platform::current();
        let mut db = SettingsDb::open(
            &db_path,
            platform,
            "01JAAAAAAAAAAAAAAAAAAAAAAA".parse().unwrap(),
        )
        .unwrap()
        .db;
        let files = read_import_files(&[fixture.root().join("config")]).unwrap();
        let current = talkloft_runtime::settings::read_checked(db.store(), platform)
            .unwrap()
            .settings;
        let imported = import(
            &files,
            &current,
            &ImportOptions::new(ImportMode::Replace, platform),
        )
        .unwrap();
        db.write(Edit::Import(imported.change)).unwrap();
    }
    let rows = || {
        talkloft_store::SettingsStore::open_read_only(&db_path)
            .unwrap()
            .read_all()
            .unwrap()
    };
    let before = rows();

    let f = Arc::clone(&fixture);
    let out = blocking(move || {
        f.talkloft_in(
            f.root(),
            &[
                "eval",
                "--manifest",
                "manifest.yaml",
                "--audio-dir",
                "audio",
                "--results-dir",
                "results",
                "--cache-dir",
                "cache",
                "--run-id",
                "db",
            ],
            &[],
        )
    })
    .await;
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!stderr(&out).contains("설정 DB가 없어"), "{}", stderr(&out));
    let snapshot =
        std::fs::read_to_string(fixture.root().join("results/db/config.snapshot.yaml")).unwrap();
    assert!(snapshot.contains("source: settings_db"), "{snapshot}");
    assert!(snapshot.contains("backend: earshot"), "{snapshot}");
    // 저장하지 않은 앱 기본값까지 채운다.
    assert!(snapshot.contains("max_chunk_ms: 12000"), "{snapshot}");
    assert_eq!(rows(), before, "eval 은 설정 DB에 쓰지 않는다");

    // `--config-dir` 실행도 설정 DB를 바꾸지 않는다.
    let f = Arc::clone(&fixture);
    let out = blocking(move || f.talkloft(&["--run-id", "dir"])).await;
    assert!(out.status.success(), "{}", stderr(&out));
    let snapshot =
        std::fs::read_to_string(fixture.root().join("results/dir/config.snapshot.yaml")).unwrap();
    assert!(snapshot.contains("source: config_dir"), "{snapshot}");
    assert_eq!(rows(), before);
}

/// 설정 DB가 없으면 그 OS 기본 설정으로 돌고 경고한다(돌기 전에 실패해도 경고는 먼저 나온다). 만들지 않는다.
#[test]
fn without_a_settings_db_eval_warns_and_does_not_create_one() {
    let fixture = Fixture::new("http://127.0.0.1:9/v1");
    let out = fixture.talkloft_in(
        fixture.root(),
        &[
            "eval",
            "--manifest",
            "manifest.yaml",
            "--audio-dir",
            "audio",
            "--results-dir",
            "results",
            "--run-id",
            "nodb",
        ],
        &[],
    );
    assert!(stderr(&out).contains("설정 DB가 없어"), "{}", stderr(&out));
    let db = talkloft_store::SettingsStore::path_in(fixture.sandbox.data_dir());
    assert!(!db.exists(), "CLI 는 설정 DB를 만들지 않는다");
}

/// `talkloft eval --stt <클라우드 ID>` 가 그 회사의 요청 꼴로 가짜 서버에 보내고(실제 API 는 부르지 않는다), 다시
/// 돌리면 그 결과를 캐시에서 읽는다(D-73 작업 D). 키는 `env:` 참조로 준다(키체인을 건드리지 않는다).
#[tokio::test(flavor = "multi_thread")]
async fn eval_runs_a_cloud_stt_provider_and_caches_its_transcript() {
    const CLOUD_TEXT: &str = "리액트 유즈 이펙트 클라우드";
    for (id, kind, path_, body) in [
        (
            "dg",
            "deepgram",
            "/v1/listen",
            serde_json::json!({ "results": { "channels": [ { "alternatives": [ { "transcript": CLOUD_TEXT } ] } ] } }),
        ),
        (
            "el",
            "elevenlabs",
            "/v1/speech-to-text",
            serde_json::json!({ "text": CLOUD_TEXT }),
        ),
    ] {
        let llm = llm_server().await;
        let cloud = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(path_))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&cloud)
            .await;
        let fixture = Arc::new(Fixture::new(&format!("{}/v1", llm.uri())));
        let config = fixture.root().join("config/config.yaml");
        let text = std::fs::read_to_string(&config).unwrap();
        let text = replace_once(
            &text,
            "    local-whisper:\n",
            &format!(
                "    {id}:\n      type: {kind}\n      base_url: {}/v1\n      api_key: env:TALKLOFT_TEST_CLOUD_KEY\n    local-whisper:\n",
                cloud.uri()
            ),
        );
        std::fs::write(&config, text).unwrap();

        let envs = [("TALKLOFT_TEST_CLOUD_KEY", "cloud-test-key")];
        for (run, hits) in [("c1", 0), ("c2", 1)] {
            let f = Arc::clone(&fixture);
            let out =
                blocking(move || f.talkloft_env(&["--run-id", run, "--stt", id, "--json"], &envs))
                    .await;
            let err = stderr(&out);
            assert!(out.status.success(), "{kind} {run}: {err}");
            let value: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
            assert_eq!(value["run"]["pipeline"]["stt"]["ai_coding"], id, "{kind}");
            assert_eq!(value["run"]["pipeline"]["cache_hits"], hits, "{kind} {run}");
            let items =
                std::fs::read_to_string(fixture.root().join(format!("results/{run}/items.jsonl")))
                    .unwrap();
            let item: serde_json::Value =
                serde_json::from_str(items.lines().next().unwrap()).unwrap();
            assert_eq!(item["texts"]["stt"], CLOUD_TEXT, "{kind} {run}");
            assert!(
                !err.contains("클라우드"),
                "받아쓴 내용은 진행 안내에 나오지 않는다: {err}"
            );
            assert!(!err.contains("cloud-test-key"), "{err}");
        }
        // 첫 실행만 보냈다(둘째는 캐시). 키는 그 회사의 헤더 꼴이다.
        let requests = cloud.received_requests().await.unwrap();
        assert!(!requests.is_empty(), "{kind}");
        let sent = requests.len();
        for request in &requests {
            match kind {
                "deepgram" => {
                    assert_eq!(
                        request.headers.get("authorization").unwrap(),
                        "Token cloud-test-key"
                    );
                    assert!(request.url.query().unwrap().contains("mip_opt_out=true"));
                }
                _ => assert_eq!(request.headers.get("xi-api-key").unwrap(), "cloud-test-key"),
            }
        }
        assert_eq!(cloud.received_requests().await.unwrap().len(), sent);
    }
}
