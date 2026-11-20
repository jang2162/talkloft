//! 조립된 파이프라인 카나리아(logging.md 「구현 규칙」 누출 시험): 실제 runtime 조립(`Runtime::start`, 설정
//! 다시 읽기)에 가짜 STT 와 로컬 가짜 LLM 서버를 넣어 카나리아 발화를 받아쓰기 끝까지 돌리고, `logs/` 의 어느 파일
//! (충돌 기록 포함)에도 카나리아가 없는지 본다. 내용 디버그 모드를 켜 두었으므로 카나리아는 `content-*.log` 에만 있다.
//!
//! 받아쓰기 흐름(녹음 세션 → STT → 사전 치환 → LLM 정리 → 트레이스 → 수정 로그)을 잇는 코드는 앱
//! (`apps/desktop/src-tauri` 의 `Dictation::process`·`history::save_correction`)에 있다. runtime 에는 그 흐름이
//! 없어서 이 시험이 core 의 같은 단계를 같은 순서로 부른다. 앱 쪽 연결은 앱의 `content_log` 시험이 본다.
//!
//! LLM 은 `config.yaml` 의 `openai_compatible` 제공자를 로컬 가짜 서버로 돌려, 조립(`Assembly::llm_chain`)과 llm
//! 크레이트의 요청 로그까지 지난다. STT 는 원격 먼저 방식(D-55)으로 원격 칸을 같은 가짜 서버로 돌린다 — 둘째 조각의
//! `prompt` 에 앞 조각의 카나리아 문장이 실려 나간다.
//!
//! 전역 구독자(`logging::init`)를 걸므로 이 파일은 시험이 하나뿐이다(이유는 `canary.rs` 머리말).

use std::collections::VecDeque;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use talkloft_config::settings::Change;
use talkloft_config::{KeyPath, Platform};
use talkloft_core::{
    AudioChunk, AudioError, AudioSource, CancelToken, Cleaner, Outcome, ProviderError,
    RecordingSession, Sensitive, SttCapabilities, SttProvider, SttRequest, SttResult, Trace,
    TraceContext, async_trait,
};
use talkloft_engine::supervisor::SupervisorOptions;
use talkloft_runtime::logging::{self, LogKind, LogOptions};
use talkloft_runtime::secrets::{MemorySecretStore, SecretStore};
use talkloft_runtime::settings::Edit;
use talkloft_runtime::{Paths, Runtime, RuntimeOptions, Secrets, SettingsSource};
use talkloft_store::{
    CorrectionSource, NewCorrection, PromptVersionSource, SensitiveText, UtteranceMode,
    UtteranceStatus,
};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// 이 표식이 내용 로그 밖 어디에서든 보이면 받아쓴 내용이 샌 것이다.
const MARK: &str = "e8c2b7";
/// STT 가 낸 문장. 「리액트」는 기본 사전이 `React` 로 바꾼다. 기본 프로필의 LLM 건너뛰기(4단어 이하)를 넘는다.
const HEARD: &str = "카나리아 e8c2b7 리액트 컴포넌트를 다시 그리는 비밀 문장이다";
/// 가짜 LLM 이 돌려주는 정리 결과.
const CLEANED: &str = "카나리아 e8c2b7 React 컴포넌트를 다시 그리는 비밀 문장이다.";
/// 사람이 기록 화면에서 고친 결과.
const CORRECTED: &str = "카나리아 e8c2b7 React 컴포넌트를 다시 그리는 비밀 문장.";

/// 조각 하나를 내고 `stop` 뒤 끝나는 마이크.
struct OneChunk {
    chunks: Mutex<VecDeque<AudioChunk>>,
    stopped: AtomicBool,
    wake: tokio::sync::Notify,
}

#[async_trait]
impl AudioSource for OneChunk {
    fn input_device(&self) -> Option<String> {
        Some("canary-mic".to_owned())
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        loop {
            if let Some(chunk) = self.chunks.lock().unwrap().pop_front() {
                return Ok(Some(chunk));
            }
            let woken = self.wake.notified();
            if self.stopped.load(Ordering::SeqCst) {
                return Ok(None);
            }
            woken.await;
        }
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.wake.notify_waiters();
    }
}

struct CanaryStt;

#[async_trait]
impl SttProvider for CanaryStt {
    fn id(&self) -> &str {
        "local"
    }

    fn capabilities(&self) -> SttCapabilities {
        SttCapabilities::default()
    }

    async fn transcribe(&self, _: SttRequest, _: CancelToken) -> Result<SttResult, ProviderError> {
        Ok(SttResult {
            text: Sensitive::from(HEARD),
            language: Some("ko".to_owned()),
            elapsed: std::time::Duration::from_millis(5),
            model: "canary-model".to_owned(),
            revision: None,
            quant: None,
            sha256_prefix: None,
            device: None,
            vocabulary_echo_removed: false,
        })
    }
}

/// 설정 화면 한 칸처럼 기기 설정 키 하나를 쓰기 경로로 바꾼다.
fn set(runtime: &Runtime, path: &str, value: serde_json::Value) {
    runtime
        .write_settings(Edit::Screen(Change::SetKey {
            path: KeyPath::parse(path),
            value,
        }))
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn canary_utterance_reaches_only_the_content_log() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().join("data"));
    let logs_dir = paths.data_dir.join("logs");

    // 앱과 같은 순서: 로그를 먼저 걸고(설정 DB가 아직 없어 기본값) runtime 을 띄운다. 수준은 `TALKLOFT_LOG=trace`
    // 와 같게 가장 자세히 둔다.
    let options = LogOptions::new(LogKind::App, &logs_dir, &Default::default())
        .with_directives(Some("trace".to_owned()));
    let logging = logging::init(options).unwrap();
    let secrets = Secrets::new(
        Arc::new(MemorySecretStore::new()) as Arc<dyn SecretStore>,
        |_| None,
    );
    let (runtime, report) = Runtime::start(RuntimeOptions {
        paths: paths.clone(),
        platform: Platform::MacOs,
        secrets,
        resource_dir: None,
        engine: SupervisorOptions::default(),
        settings: SettingsSource::Database,
    })
    .unwrap();
    assert!(report.settings_created, "첫 실행이어야 한다");
    assert!(!logging.content().is_active());

    // 사람이 설정을 바꾼다: LLM 체인을 로컬 제공자 하나로, 그 주소를 가짜 서버로, 추론 끄기(`reasoning_effort`,
    // 결정 3)를 켜고, 내용 디버그 모드를 1시간.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "chatcmpl-canary",
            "object": "chat.completion",
            "model": "qwen3:8b",
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": CLEANED },
                "finish_reason": "stop"
            }],
            "usage": { "prompt_tokens": 40, "completion_tokens": 12, "total_tokens": 52 }
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/audio/transcriptions"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "text": HEARD })),
        )
        .mount(&server)
        .await;
    set(
        &runtime,
        "stt.providers.remote",
        serde_json::json!({
            "type": "openai_compatible",
            "base_url": format!("{}/v1", server.uri()),
            "model": "whisper-large-v3-turbo",
        }),
    );
    set(&runtime, "stt.remote", serde_json::json!("remote"));
    set(&runtime, "stt.mode", serde_json::json!("remote_first"));
    let until = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(1);
    set(&runtime, "llm.chain", serde_json::json!(["local"]));
    set(
        &runtime,
        "llm.providers.local.base_url",
        serde_json::json!(format!("{}/v1", server.uri())),
    );
    set(
        &runtime,
        "llm.providers.local.reasoning_effort",
        serde_json::json!("none"),
    );
    set(
        &runtime,
        "logging.content_debug_until",
        serde_json::json!(until.to_string()),
    );
    let outcome = runtime.reload();
    assert!(outcome.applied, "{:?}", outcome.diagnostics);
    let assembly = runtime.assembly();
    let warnings = logging.apply_config(&assembly.config().config.logging);
    assert!(warnings.is_empty(), "{warnings:?}");
    let content = logging.content();
    assert!(content.is_active());

    // 녹음 세션 → STT(원격 가짜 서버, 이 기기 칸은 가짜) → 사전 치환 → LLM 정리(가짜 서버) → 트레이스 기록.
    // 기본 방식이 원격 먼저라 방식을 적지 않은 프로필의 경로는 원격 → 이 기기다.
    let profile = assembly
        .config()
        .profiles
        .profiles
        .iter()
        .find(|p| p.stt.mode.is_none() && p.stt.provider.is_none())
        .expect("기본 방식을 따르는 프로필");
    let route = assembly
        .stt_route(assembly.stt_provider_name(Some(profile)))
        .expect("경로가 풀린다");
    assert_eq!(route.remote(), Some("remote"));
    let mic = Arc::new(OneChunk {
        chunks: Mutex::new(VecDeque::from([
            AudioChunk {
                pcm: Arc::from(vec![0.0_f32; 16_000]),
                start_ms: 0,
                end_ms: 1_000,
                weak: None,
            },
            AudioChunk {
                pcm: Arc::from(vec![0.0_f32; 16_000]),
                start_ms: 1_000,
                end_ms: 2_000,
                weak: None,
            },
        ])),
        stopped: AtomicBool::new(false),
        wake: tokio::sync::Notify::new(),
    });
    let stt = Arc::new(assembly.stt_chain([
        assembly.remote_stt("remote").unwrap(),
        Arc::new(CanaryStt) as Arc<dyn SttProvider>,
    ]));
    let session = RecordingSession::start(
        mic as Arc<dyn AudioSource>,
        stt,
        assembly.stt_settings(Some(profile)),
    );
    let cancel = session.cancel_token();
    let output = session.finish().await;
    let chunk_providers: Vec<&str> = output
        .transcript
        .chunks
        .iter()
        .map(|c| c.provider.as_str())
        .collect();
    assert_eq!(chunk_providers, ["remote", "remote"]);
    let mut trace = Trace::from_session(
        output,
        assembly.replacer(),
        TraceContext {
            app_id: Some("com.apple.TextEdit".to_owned()),
            profile_id: Some(profile.id.clone()),
            mode: Some(UtteranceMode::Dictate),
        },
    );
    let chain = assembly.profile_llm_chain(Some(profile)).unwrap();
    let cleaner = Cleaner::new(
        profile,
        &assembly.config().prompts,
        &assembly.config().dictionary,
        PromptVersionSource::AppUpdate,
    );
    trace.run_llm(&chain, &cleaner, &cancel).await;
    let id = trace.id();
    let replaced = trace.replaced.as_ref().expect("치환 결과").text.clone();
    assert!(
        replaced.expose().contains("React"),
        "사전 치환이 돌지 않았다"
    );
    let Outcome::Insert(final_text) = trace.outcome() else {
        panic!("입력할 결과가 없다: {:?}", trace.outcome());
    };
    let final_text = final_text.clone();
    assert_eq!(final_text.expose(), CLEANED, "LLM 정리 결과가 아니다");
    let status = UtteranceStatus::Inserted;

    // 앱의 `record_content` 와 같은 단계 이름으로 내용 로그에 남긴다.
    content.record(id, "stt", &trace.session.transcript.text);
    content.record(id, "replaced", &replaced);
    content.record(id, "final", &final_text);
    runtime
        .trace_recorder()
        .record(&trace, status)
        .wait()
        .await
        .unwrap();
    tracing::info!(utterance = %id, status = status.as_str(), "dictation finished");

    // 기록 화면에서 고친다(수정 로그).
    let correction = runtime
        .store()
        .lock()
        .unwrap()
        .add_correction(&NewCorrection {
            utterance_id: id,
            device_id: runtime.device_id(),
            corrected_text: SensitiveText::new(CORRECTED),
            source: CorrectionSource::HistoryEdit,
            edit_ops_json: None,
            use_as_example: false,
        })
        .unwrap();
    tracing::info!(utterance = %id, correction = %correction.id, chars = CORRECTED.chars().count(), "correction saved");

    // 받아쓴 내용이 실제로 파이프라인을 지났다: LLM 서버가 받았고, DB 에 남았다. 아니면 아래 「없다」는 아무것도 보지 않은 것이다.
    let requests = server.received_requests().await.unwrap();
    let (stt_requests, requests): (Vec<_>, Vec<_>) = requests
        .into_iter()
        .partition(|r| r.url.path().ends_with("/audio/transcriptions"));
    assert_eq!(stt_requests.len(), 2);
    // 둘째 조각의 `prompt` 에 앞 조각의 카나리아 문장이 실렸다.
    assert!(!String::from_utf8_lossy(&stt_requests[0].body).contains(MARK));
    assert!(String::from_utf8_lossy(&stt_requests[1].body).contains(MARK));
    assert_eq!(requests.len(), 1);
    assert!(String::from_utf8_lossy(&requests[0].body).contains(MARK));
    // 결정 3: 트레이스 `llm_params_json` 은 제공자가 실제로 보낸 매개변수(본문에서 내용과 `model` 을 뺀 것)다.
    let mut sent: serde_json::Value = requests[0].body_json().unwrap();
    let sent = sent.as_object_mut().unwrap();
    sent.remove("model");
    sent.remove("messages");
    assert_eq!(
        sent["reasoning_effort"], "none",
        "설정의 reasoning_effort 가 요청에 없다"
    );
    assert_eq!(sent["temperature"], serde_json::json!(0.0));
    {
        let store = runtime.store().lock().unwrap();
        let row = store.get_utterance(&id).unwrap().expect("발화 행");
        let recorded: serde_json::Value = serde_json::from_str(
            row.fields
                .llm_params_json
                .as_deref()
                .expect("llm_params_json"),
        )
        .unwrap();
        assert_eq!(
            recorded,
            serde_json::json!([{ "provider": "local", "params": sent }])
        );
        assert!(row.fields.raw_text.unwrap().expose().contains(MARK));
        assert!(row.fields.final_text.unwrap().expose().contains(MARK));
        let latest = store.latest_correction(&id).unwrap().expect("수정 행");
        assert!(latest.corrected_text.expose().contains(MARK));
    }

    // 충돌 기록: 직전 로그 200줄과 패닉 메시지가 남는다. 패닉 메시지에 넣은 내용은 `Sensitive` 라 가려진다.
    let crashed = std::thread::spawn(|| {
        panic!("pipeline-canary-crash {}", Sensitive::from(HEARD));
    })
    .join();
    assert!(crashed.is_err());

    drop(content);
    drop(chain);
    drop(assembly);
    drop(runtime);
    drop(logging);

    let mut general = String::new();
    let mut crash = String::new();
    let mut content_log = String::new();
    let mut names = Vec::new();
    for entry in fs::read_dir(&logs_dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(path.is_file(), "로그 폴더에 폴더가 있다: {name}");
        let text = fs::read_to_string(&path).unwrap();
        if name.starts_with("content-") {
            content_log.push_str(&text);
        } else {
            assert!(!text.contains(MARK), "{name} 에 내용이 샜다:\n{text}");
            assert!(!text.contains("카나리아"), "{name} 에 내용이 샜다:\n{text}");
            if name.starts_with("crash-") {
                crash.push_str(&text);
            } else if name.starts_with("app-") {
                general.push_str(&text);
            }
        }
        names.push(name);
    }
    names.sort();

    // 로그가 실제로 모였다: 이 발화를 처음부터 끝까지 적었고, 충돌 기록이 그 줄을 담았다.
    let id = id.to_string();
    for needle in [
        "recording finished",
        "dictionary applied",
        "llm chain finished",
        "dictation finished",
        "correction saved",
    ] {
        assert!(
            general
                .lines()
                .any(|l| l.contains(needle) && l.contains(&id)),
            "{needle} ({id}) 가 일반 로그에 없다:\n{general}"
        );
    }
    // LLM 요청이 HTTP 클라이언트 로그(가장 자세한 수준)까지 지났다. llm 크레이트는 성공한 요청을 따로 남기지 않는다.
    assert!(
        general.contains("hyper_util") && general.contains("connected to 127.0.0.1"),
        "HTTP 클라이언트 로그가 없다:\n{general}"
    );
    assert!(
        crash.contains("pipeline-canary-crash"),
        "{names:?}\n{crash}"
    );
    assert!(
        crash.contains(&id),
        "충돌 기록에 직전 로그가 없다:\n{crash}"
    );
    // 내용 디버그 모드: 카나리아는 내용 로그에만, 단계마다 있다.
    for label in ["stt", "replaced", "final"] {
        assert!(
            content_log
                .lines()
                .any(|l| l.contains(&format!("\"label\":\"{label}\"")) && l.contains(MARK)),
            "{label} 가 내용 로그에 없다:\n{content_log}"
        );
    }
}
