//! 통합 처리 동등 시험(D-74 작업 D, D-72 「결과가 같은지 보는 방법」의 결정적 단계 꼴): 같은 가짜 STT·LLM 업스트림을
//! (1) 기기의 단계별 체인으로, (2) 루프백 임의 포트에 띄운 실제 통합 서버(`talkloft-server`, 계정 DB 의 릴레이 기기)를 거쳐
//! 돌려 **최종 글·`prompt_version_id`·출력 검사 판정**이 같은지 본다. 업스트림이 받은 STT·LLM 요청도 같은지 본다(오디오
//! 본문만 빼고 — 릴레이 길은 Opus 왕복을 거친다).
//!
//! 입력은 저장소의 합성 시험 픽스처(`eval/fixtures/synthetic-manifest.yaml`, 매니페스트 형식, D-83)의 `verbatim`(가짜 STT 의
//! 답)과 `expected`(가짜 LLM 의 답)다. 개인 평가 매니페스트는 저장소에 없어 읽지 않는다. 세 발화에
//! 하나는 가짜 LLM 이 정답을 네 번 되풀이해 출력 검사(길이 비율)에 걸리게 한다 — 두 길이 같은 판정으로 `raw` 에 떨어지는지
//! 본다. 실제 STT·LLM·클라우드 API 는 부르지 않는다. 끝나면 릴레이와 가짜 서버를 끈다(시험 런타임이 끝날 때).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use secrecy::SecretString;
use serde_json::{Value, json};
use talkloft_config::pipeline::{PipelineMode, RelayConfig};
use talkloft_config::{ConfigSet, Platform, Profile, SecretRef};
use talkloft_core::{
    AudioChunk, AudioError, AudioSource, CancelToken, Outcome, PipelineResult, PipelineStatus,
    PromptVersionSource, RecordingSession, SttProvider, Trace, TraceContext, async_trait,
};
use talkloft_host::relay::{UtteranceMeta, device_cleaner};
use talkloft_host::secrets::{MemorySecretStore, SecretStore};
use talkloft_host::{Assembly, Host, HostOptions, Secrets, SettingsSource};
use talkloft_server::{RelayState, Roles, Server, ServerOptions};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// 지금 돌리는 발화의 가짜 답과, 업스트림이 받은 요청.
#[derive(Default)]
struct Script {
    stt_text: String,
    llm_text: String,
    stt_requests: Vec<BTreeMap<String, String>>,
    llm_requests: Vec<Value>,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<Script>>);

impl Respond for Fake {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let path = request.url.path();
        let mut script = self.0.lock().unwrap();
        if path.ends_with("/audio/transcriptions") {
            script.stt_requests.push(form_fields(request));
            ResponseTemplate::new(200).set_body_json(json!({ "text": script.stt_text }))
        } else if path.ends_with("/chat/completions") {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            if body["max_tokens"] == json!(1) {
                // 준비 운전(D-54). 기기 단계별 길은 이 시험에서 준비 운전을 띄우지 않으므로 견주지 않는다.
                return ResponseTemplate::new(200).set_body_json(chat("Hi"));
            }
            script.llm_requests.push(body);
            ResponseTemplate::new(200).set_body_json(chat(&script.llm_text))
        } else {
            // `/models`(릴레이 상태 확인): 404 도 살아 있음이다.
            ResponseTemplate::new(404)
        }
    }
}

fn chat(text: &str) -> Value {
    json!({
        "model": "fake-llm",
        "choices": [{ "message": { "role": "assistant", "content": text }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 11, "completion_tokens": 7 },
    })
}

/// multipart 본문의 글자 칸(`file` 밖). 경계 글자는 요청마다 달라 칸만 견준다.
fn form_fields(request: &Request) -> BTreeMap<String, String> {
    let body = String::from_utf8_lossy(&request.body);
    let mut fields = BTreeMap::new();
    for part in body
        .split("Content-Disposition: form-data; name=\"")
        .skip(1)
    {
        let Some((name, rest)) = part.split_once('"') else {
            continue;
        };
        if name == "file" {
            continue;
        }
        let value = rest
            .split_once("\r\n\r\n")
            .map(|(_, v)| v)
            .unwrap_or("")
            .split("\r\n--")
            .next()
            .unwrap_or("");
        fields.insert(name.to_owned(), value.to_owned());
    }
    fields
}

/// 조각 하나를 내는 녹음(VAD 없이). 두 길이 같은 조각 경계를 쓴다.
struct OneChunk(Mutex<Option<AudioChunk>>);

impl OneChunk {
    fn new() -> Arc<Self> {
        let pcm: Vec<f32> = (0..16_000)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 16_000.0).sin() * 0.2)
            .collect();
        Arc::new(Self(Mutex::new(Some(AudioChunk {
            pcm: pcm.into(),
            start_ms: 0,
            end_ms: 1000,
            weak: None,
        }))))
    }
}

#[async_trait]
impl AudioSource for OneChunk {
    fn input_device(&self) -> Option<String> {
        None
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        Ok(self.0.lock().unwrap().take())
    }

    fn stop(&self) {}
}

const TOKEN_NAME: &str = "relay-home";

/// 시험 사전에 더하는 치환(찾을 것, 바꿀 것). 픽스처에 여러 번 나오는 낱말이다.
const REPLACEMENTS: [(&str, &str); 2] = [("Next.js", "NextJS"), ("pnpm", "PNPM")];

/// 언어 층을 내장 기본 층과 다르게 고른 프로필(혼용 칸 없음).
const OTHER_LAYER_PROFILE: &str = "messenger";

/// 그 OS 처음 값 위에 가짜 업스트림을 가리키는 STT `gpu`·LLM `gpu-llm` 과 릴레이 `home` 을 둔 설정.
fn device_config(fake: &str, relay: &str) -> ConfigSet {
    let dir = tempfile::tempdir().unwrap();
    let (host, _) = Host::open(HostOptions {
        data_dir: dir.path().join("data"),
        platform: Platform::MacOs,
        secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
        device_name: "test-host".to_owned(),
        settings: SettingsSource::Fixed(Box::new(talkloft_config::settings::initial_settings(
            Platform::MacOs,
        ))),
    })
    .unwrap();
    let mut config = host.assembly().config().as_ref().clone();
    config.config.stt.providers.insert(
        "gpu".into(),
        serde_json::from_value(json!({
            "type": "openai_compatible", "base_url": format!("{fake}/v1"), "model": "fake-whisper",
            "timeout_ms": 3000, "vocabulary": true
        }))
        .unwrap(),
    );
    config.config.llm.providers.insert(
        "gpu-llm".into(),
        serde_json::from_value(json!({
            "type": "openai_compatible", "base_url": format!("{fake}/v1"), "model": "fake-llm",
            "timeout_ms": 3000
        }))
        .unwrap(),
    );
    config.config.llm.chain = vec!["gpu-llm".into()];
    // 픽스처 `verbatim` 몇 발화에 실제로 걸리는 치환. 처음 값의 사전은 픽스처에 걸리지 않아 `raw == replaced` 이고,
    // 그러면 두 길의 치환이 달라도(릴레이가 빈 사전으로 치환하거나 묶음이 치환 항목을 빠뜨려도) 같은 글이 나온다.
    config
        .dictionary
        .replacements
        .extend(
            REPLACEMENTS
                .iter()
                .map(|(from, to)| talkloft_config::dictionary::Replacement {
                    pattern: (*from).to_owned(),
                    to: (*to).to_owned(),
                    regex: false,
                    particles: true,
                }),
        );
    for profile in &mut config.profiles.profiles {
        profile.llm.chain = Some(vec!["gpu-llm".into()]);
        profile.llm.command_chain = None;
        // 한 프로필은 내장 기본 층과 다른 언어 층(혼용 칸 없음)이다. 릴레이가 묶음의 층 대신 기본 층으로 정리하면 그 프로필의
        // 프롬프트 판·LLM 요청이 갈린다(D-76).
        if profile.id == OTHER_LAYER_PROFILE {
            profile.language.mixed = Some(Vec::new());
        }
    }
    let pipeline = &mut config.config.pipeline;
    pipeline.mode = PipelineMode::Integrated;
    pipeline.relay = Some("home".into());
    pipeline.relays.insert(
        "home".into(),
        RelayConfig {
            base_url: relay.to_owned(),
            token: SecretRef::Keychain(TOKEN_NAME.into()),
            timeout_ms: None,
            finish_timeout_ms: None,
            opus_kbps: None,
        },
    );
    config
}

/// 같은 가짜 업스트림을 가리키는 `relay.yaml`(앱과 같은 제공자 꼴·같은 모델·같은 시간 제한). STT 는 두 쪽 모두 용어를 싣는다
/// (`vocabulary: true`) — 기본값(`false`)이면 용어 목록이 요청에 가지 않아 묶음의 사전·`use_vocabulary` 를 견주지 못한다.
fn relay_yaml(fake: &str) -> String {
    format!(
        "stt:\n  - id: gpu\n    type: openai_compatible\n    base_url: {fake}/v1\n    model: fake-whisper\n    timeout_ms: 3000\n    vocabulary: true\n\
         llm:\n  - id: gpu-llm\n    type: openai_compatible\n    base_url: {fake}/v1\n    model: fake-llm\n    timeout_ms: 3000\n"
    )
}

struct RunningRelay {
    url: String,
    token: String,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl RunningRelay {
    async fn start(fake: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("relay")).unwrap();
        std::fs::write(dir.path().join("relay/relay.yaml"), relay_yaml(fake)).unwrap();
        let server = Server::open(ServerOptions {
            data_dir: dir.path().to_owned(),
            roles: "relay".parse::<Roles>().unwrap(),
            public_url: None,
            admin: None,
            migrate_on_start: true,
            max_sessions: 32,
            trust_proxy: None,
        })
        .unwrap();
        assert_eq!(server.relay.as_ref().unwrap().state(), RelayState::Ready);
        let account = server.db.create_account("parity", true, 0).unwrap();
        let (_, token) = server
            .db
            .create_relay_device(&account, "parity", 0)
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            talkloft_server::run(&server, listener, async {
                let _ = stopped.await;
            })
            .await
            .unwrap();
        });
        Self {
            url,
            token,
            stop: Some(stop),
            task,
            _dir: dir,
        }
    }

    async fn shut_down(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let _ = tokio::time::timeout(Duration::from_secs(5), &mut self.task).await;
    }
}

/// 한 길의 결과 가운데 견주는 것.
struct Result_ {
    final_text: Option<String>,
    prompt_version_id: Option<String>,
    /// 출력 검사가 결과를 받아들였는가(`Some(true)` 통과, `Some(false)` 걸려 `raw`, `None` 정리 안 함).
    guard_passed: Option<bool>,
    stt_request: Vec<BTreeMap<String, String>>,
    llm_request: Vec<Value>,
}

fn final_text(trace: &Trace) -> Option<String> {
    match trace.outcome() {
        Outcome::Insert(text) => Some(text.expose().clone()),
        Outcome::Empty => Some(String::new()),
        Outcome::Failed | Outcome::Cancelled => None,
    }
}

fn take_requests(script: &Arc<Mutex<Script>>) -> (Vec<BTreeMap<String, String>>, Vec<Value>) {
    let mut s = script.lock().unwrap();
    (
        std::mem::take(&mut s.stt_requests),
        std::mem::take(&mut s.llm_requests),
    )
}

fn stt_chain(assembly: &Assembly) -> Arc<talkloft_core::SttChain> {
    let gpu: Arc<dyn SttProvider> = assembly.remote_stt("gpu").unwrap();
    Arc::new(assembly.stt_chain([gpu]))
}

/// (1) 기기 단계별: 데스크톱 받아쓰기와 같은 조각 → STT 체인 → 사전 치환 → 정리(출력 검사).
async fn run_steps(
    assembly: &Assembly,
    profile: Option<&Profile>,
    script: &Arc<Mutex<Script>>,
) -> Result_ {
    let session = RecordingSession::start(
        OneChunk::new(),
        stt_chain(assembly),
        assembly.stt_settings(profile),
    );
    let out = session.finish().await;
    let mut trace = Trace::from_session(out, &assembly.replacer(profile), TraceContext::default());
    let no_profile = talkloft_host::relay::no_profile();
    // 데스크톱 받아쓰기와 같이 그 프로필의 언어 층과 합친 사전으로 조립한다(D-76).
    let cleaner = assembly.cleaner(
        profile.unwrap_or(&no_profile),
        PromptVersionSource::UserEdit,
    );
    let chain = assembly.profile_llm_chain(profile).unwrap();
    trace.run_llm(&chain, &cleaner, &CancelToken::new()).await;
    let guard_passed = trace.llm.as_ref().map(|llm| match &llm.output {
        talkloft_core::LlmOutput::Provider { .. } => true,
        talkloft_core::LlmOutput::Raw { .. } | talkloft_core::LlmOutput::Cancelled => false,
    });
    let (stt_request, llm_request) = take_requests(script);
    Result_ {
        final_text: final_text(&trace),
        prompt_version_id: trace
            .llm
            .as_ref()
            .map(|llm| llm.prompt.version_id().as_str().to_owned()),
        guard_passed,
        stt_request,
        llm_request,
    }
}

/// (2) 릴레이를 거친 통합 처리: host 가 고른 `IntegratedPipeline`, 같은 조각, 기기가 묶음으로 조립한 프롬프트.
async fn run_relay(
    assembly: &Assembly,
    profile: Option<&Profile>,
    script: &Arc<Mutex<Script>>,
) -> (Result_, Option<String>) {
    let start = assembly
        .integrated_pipeline(profile, None, UtteranceMeta::default())
        .unwrap()
        .expect("통합 처리 프로필");
    let session = RecordingSession::start_integrated(
        OneChunk::new(),
        stt_chain(assembly),
        assembly.stt_settings(profile),
        start.pipeline,
    );
    let out = session.finish().await;
    let mut trace = Trace::from_session(out, &assembly.replacer(profile), TraceContext::default());
    let outcome = trace
        .integrated()
        .unwrap_or_else(|| {
            panic!(
                "릴레이가 처리해야 한다: {:?}",
                trace.session.pipeline.as_ref().map(|r| match &r.result {
                    PipelineResult::Fallback(kind) => kind.as_str(),
                    _ => "?",
                })
            )
        })
        .clone();
    trace.set_integrated_prompt(&device_cleaner(
        &start.bundle,
        PromptVersionSource::UserEdit,
    ));
    let recorded = trace
        .to_new_utterance(ulid_device(), talkloft_store::UtteranceStatus::Inserted)
        .fields
        .prompt_version_id
        .map(|id| id.as_str().to_owned());
    let guard_passed = match (&outcome.status, outcome.trace.llm_skipped_reason.as_deref()) {
        (PipelineStatus::Ok, None) => Some(true),
        (PipelineStatus::Fallback(_), _) => Some(false),
        _ => None,
    };
    let (stt_request, llm_request) = take_requests(script);
    (
        Result_ {
            final_text: final_text(&trace),
            prompt_version_id: guard_passed.and(outcome.trace.prompt_version_id.clone()),
            guard_passed,
            stt_request,
            llm_request,
        },
        recorded,
    )
}

fn ulid_device() -> talkloft_store::DeviceId {
    let store = talkloft_store::Store::open_in_memory().unwrap();
    store.register_device("parity").unwrap().id
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn steps_and_relay_give_the_same_result_for_the_manifest() {
    let manifest_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/fixtures/synthetic-manifest.yaml");
    let manifest = talkloft_eval::Manifest::load(&manifest_path).unwrap();

    let script = Arc::new(Mutex::new(Script::default()));
    let fake = MockServer::start().await;
    Mock::given(wiremock::matchers::any())
        .respond_with(Fake(Arc::clone(&script)))
        .mount(&fake)
        .await;
    let relay = RunningRelay::start(&fake.uri()).await;

    let config = device_config(&fake.uri(), &relay.url);
    let store = Arc::new(MemorySecretStore::new());
    store
        .set(TOKEN_NAME, &SecretString::from(relay.token.clone()))
        .unwrap();
    let secrets = Secrets::new(store, |_| None::<OsString>);
    let assembly = Assembly::build(Arc::new(config), &secrets).unwrap();

    let mut compared = 0;
    let mut other_layer = 0;
    let (mut passed, mut rejected, mut replaced) = (0, 0, 0);
    for (i, item) in manifest.items.iter().enumerate() {
        let (Some(verbatim), Some(expected)) = (&item.verbatim, &item.expected) else {
            continue;
        };
        let trap = i % 3 == 2;
        {
            let mut s = script.lock().unwrap();
            s.stt_text = verbatim.expose().clone();
            s.llm_text = if trap {
                // 출력 검사(길이 비율)에 걸리는 답.
                [expected.expose().as_str(); 4].join(" ")
            } else {
                expected.expose().clone()
            };
        }
        let profile = assembly.config().profiles.get(&item.profile).cloned();
        let steps = run_steps(&assembly, profile.as_ref(), &script).await;
        let (through_relay, recorded) = run_relay(&assembly, profile.as_ref(), &script).await;

        // 칸별로 견준다. 실패 메시지에는 발화 ID 와 칸 이름만 싣는다(픽스처 글·프롬프트를 싣지 않는다).
        let id = &item.id;
        assert!(
            steps.final_text == through_relay.final_text,
            "{id} final_text"
        );
        assert!(
            steps.prompt_version_id == through_relay.prompt_version_id,
            "{id} prompt_version_id"
        );
        assert!(
            steps.guard_passed == through_relay.guard_passed,
            "{id} guard_passed"
        );
        assert!(
            steps.stt_request == through_relay.stt_request,
            "{id} stt_request"
        );
        assert!(
            steps.llm_request == through_relay.llm_request,
            "{id} llm_request"
        );
        // 치환이 이 발화에 걸렸으면 LLM 요청의 전사는 `verbatim` 이 아니라 치환한 글이다.
        if REPLACEMENTS
            .iter()
            .any(|(from, _)| verbatim.expose().contains(from))
        {
            assert!(
                steps.llm_request.iter().all(|body| {
                    let body = body.to_string();
                    REPLACEMENTS.iter().any(|(_, to)| body.contains(to))
                }),
                "{id} replaced transcript"
            );
            if !steps.llm_request.is_empty() {
                replaced += 1;
            }
        }
        // 용어 목록이 STT 요청에 실제로 실렸다(묶음의 사전·`use_vocabulary` 를 견준 것이다).
        assert!(
            steps
                .stt_request
                .iter()
                .all(|f| f.get("prompt").is_some_and(|p| !p.is_empty())),
            "{id} stt vocabulary"
        );
        // 기록의 프롬프트 판(기기가 묶음으로 조립한 것)도 같다. 정리를 부르지 않은 발화는 둘 다 비어 있다.
        assert!(
            recorded == steps.prompt_version_id,
            "{id} recorded prompt_version_id"
        );
        match steps.guard_passed {
            Some(true) => passed += 1,
            Some(false) => rejected += 1,
            None => {}
        }
        if item.profile == OTHER_LAYER_PROFILE && steps.prompt_version_id.is_some() {
            other_layer += 1;
        }
        compared += 1;
    }
    relay.shut_down().await;

    // 픽스처가 비었거나 정리가 한 번도 돌지 않으면 아무것도 견주지 않은 것이다.
    assert_eq!(compared, manifest.items.len(), "정답 없는 항목이 있다");
    assert!(compared >= 10, "compared {compared}");
    assert!(
        passed > 0 && rejected > 0,
        "passed {passed}, rejected {rejected}"
    );
    // 치환이 한 번도 LLM 요청에 걸리지 않으면 치환 단계를 견주지 않은 것이다.
    assert!(replaced > 0, "replaced {replaced}");
    // 기본과 다른 언어 층으로 정리한 발화가 없으면 묶음의 `language` 를 견주지 않은 것이다.
    assert!(other_layer > 0, "other language layer {other_layer}");
    // 출력(성공·실패 모두)에 내용을 싣지 않는다 — 발화 ID·칸 이름·개수만.
    eprintln!(
        "relay parity: {compared} items, guard passed {passed}, rejected {rejected}, replaced {replaced}, other language layer {other_layer}"
    );
}
