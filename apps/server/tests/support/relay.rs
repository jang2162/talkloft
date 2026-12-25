//! 맞물림 시험의 공용 도구: 루프백 임의 포트로 띄운 실제 통합 서버(계정 DB 의 토큰), 가짜 업스트림 HTTP 서버(OpenAI 호환
//! STT·LLM·`/models`), 기기처럼 요청을 보내는 클라이언트. 실제 STT·LLM·클라우드 API 는 부르지 않는다.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};
use talkloft_relay::bundle::{Bundle, BundleLlm, BundlePrompts, BundleStt, WireBundle};
use talkloft_relay::{AppState, HealthTiming, SessionSettings};
use talkloft_relay_proto::{
    CHUNK_CONTENT_TYPE, ConfigBundle, FinishRequest, OpenSession, PROTOCOL_HEADER,
    PROTOCOL_VERSION, UtteranceMeta, path,
};
use talkloft_server::{DbAuth, RelayState, RelayStore, Server, UsageRecorder};
use talkloft_sync_server::Db;
use talkloft_sync_server::db::NewInvite;

/// 따로 스레드에서 도는 HTTP 서버 하나. 버리면 멈춘다.
pub struct Served {
    pub addr: SocketAddr,
    pub url: String,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Served {
    /// `make` 는 그 서버의 런타임 안에서 라우터를 만든다(상태 확인·청소 작업을 띄울 수 있게).
    pub fn start(make: impl FnOnce() -> Router + Send + 'static) -> Self {
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let (addr_tx, addr_rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let router = make();
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                addr_tx.send(listener.local_addr().unwrap()).unwrap();
                axum::serve(listener, router)
                    .with_graceful_shutdown(async {
                        let _ = stopped.await;
                    })
                    .await
                    .unwrap();
            });
        });
        let addr = addr_rx.recv().unwrap();
        Self {
            addr,
            url: format!("http://{addr}"),
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

// ---- 가짜 업스트림 ----

/// 가짜 업스트림이 어떻게 답할지와 받은 것.
#[derive(Default)]
pub struct FakeState {
    /// STT 답. 비면 `default_text`.
    pub stt_texts: Mutex<VecDeque<String>>,
    pub default_text: Mutex<String>,
    /// 참이면 STT·LLM 이 500 을 낸다.
    pub fail: AtomicBool,
    /// 참이면 `/models` 가 503 을 낸다(상태 확인에서 꺼짐).
    pub models_down: AtomicBool,
    /// 참이면 준비 운전 요청(`max_tokens: 1`)이 `release_warm_up` 까지 멈춘다.
    pub hold_warm_up: AtomicBool,
    pub warm_up_released: tokio::sync::Notify,
    /// 참이면 LLM 의 답이 길이에서 잘린다(`finish_reason: length`).
    pub cut: AtomicBool,
    /// 참이면 LLM 이 토큰 수를 알리지 않는다.
    pub no_token_counts: AtomicBool,
    /// 참이면 STT·LLM 이 1초 뒤에 답한다.
    pub slow: AtomicBool,
    /// LLM 이 답에 붙일 꼬리. 비면 받은 글을 그대로 돌려준다.
    pub llm_suffix: Mutex<String>,
    /// 받은 STT 요청의 `prompt`(문맥)·`language`.
    pub stt_prompts: Mutex<Vec<Option<String>>>,
    pub stt_languages: Mutex<Vec<Option<String>>>,
    pub stt_calls: AtomicU32,
    pub llm_calls: AtomicU32,
    pub warm_ups: AtomicU32,
    pub models_calls: AtomicU32,
    /// 받은 LLM 요청 본문(시험이 내용을 본다).
    pub llm_bodies: Mutex<Vec<Value>>,
}

pub struct FakeUpstream {
    pub state: Arc<FakeState>,
    pub served: Served,
}

impl FakeUpstream {
    pub fn start() -> Self {
        let state = Arc::new(FakeState::default());
        *state.default_text.lock().unwrap() = "the quick brown fox jumps".to_owned();
        let shared = Arc::clone(&state);
        let served = Served::start(move || {
            Router::new()
                .route("/v1/audio/transcriptions", post(fake_stt))
                .route("/v1/chat/completions", post(fake_llm))
                .route("/v1/models", get(fake_models))
                .with_state(shared)
        });
        Self { state, served }
    }

    /// 업스트림의 `base_url`(`/v1` 까지).
    pub fn base_url(&self) -> String {
        format!("{}/v1", self.served.url)
    }

    pub fn say(&self, texts: &[&str]) {
        let mut queue = self.state.stt_texts.lock().unwrap();
        queue.extend(texts.iter().map(|t| (*t).to_owned()));
    }

    pub fn release_warm_up(&self) {
        self.state.hold_warm_up.store(false, Ordering::SeqCst);
        self.state.warm_up_released.notify_waiters();
    }
}

async fn fake_stt(State(state): State<Arc<FakeState>>, mut form: Multipart) -> Response {
    state.stt_calls.fetch_add(1, Ordering::SeqCst);
    let mut prompt = None;
    let mut language = None;
    while let Ok(Some(field)) = form.next_field().await {
        let name = field.name().unwrap_or("").to_owned();
        let value = field.bytes().await.unwrap_or_default();
        match name.as_str() {
            "prompt" => prompt = Some(String::from_utf8_lossy(&value).into_owned()),
            "language" => language = Some(String::from_utf8_lossy(&value).into_owned()),
            _ => {}
        }
    }
    state.stt_prompts.lock().unwrap().push(prompt);
    state.stt_languages.lock().unwrap().push(language);
    if state.fail.load(Ordering::SeqCst) {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    dawdle(&state).await;
    let text = state
        .stt_texts
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or_else(|| state.default_text.lock().unwrap().clone());
    axum::Json(json!({ "text": text })).into_response()
}

async fn fake_llm(State(state): State<Arc<FakeState>>, body: axum::Json<Value>) -> Response {
    let body = body.0;
    if body["max_tokens"] == json!(1) {
        state.warm_ups.fetch_add(1, Ordering::SeqCst);
        if state.hold_warm_up.load(Ordering::SeqCst) {
            let released = state.warm_up_released.notified();
            if state.hold_warm_up.load(Ordering::SeqCst) {
                released.await;
            }
        }
        return axum::Json(chat_reply("Hi", &body)).into_response();
    }
    state.llm_calls.fetch_add(1, Ordering::SeqCst);
    state.llm_bodies.lock().unwrap().push(body.clone());
    if state.fail.load(Ordering::SeqCst) {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    // 마지막 user 메시지의 <TRANSCRIPT> 안을 그대로 돌려준다(출력 검사를 지난다).
    let last = body["messages"]
        .as_array()
        .and_then(|m| m.last())
        .and_then(|m| m["content"].as_str())
        .unwrap_or("")
        .to_owned();
    let inner = last
        .rsplit_once("<TRANSCRIPT>")
        .map_or(last.as_str(), |(_, rest)| rest)
        .trim_end_matches("</TRANSCRIPT>")
        .to_owned();
    let text = format!("{inner}{}", state.llm_suffix.lock().unwrap());
    dawdle(&state).await;
    let mut reply = chat_reply(&text, &body);
    if state.cut.load(Ordering::SeqCst) {
        reply["choices"][0]["finish_reason"] = json!("length");
    }
    if state.no_token_counts.load(Ordering::SeqCst) {
        reply.as_object_mut().unwrap().remove("usage");
    }
    axum::Json(reply).into_response()
}

async fn dawdle(state: &FakeState) {
    if state.slow.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

fn chat_reply(text: &str, body: &Value) -> Value {
    json!({
        "model": body["model"],
        "choices": [{ "message": { "role": "assistant", "content": text }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 11, "completion_tokens": 7 },
    })
}

async fn fake_models(State(state): State<Arc<FakeState>>) -> Response {
    state.models_calls.fetch_add(1, Ordering::SeqCst);
    if state.models_down.load(Ordering::SeqCst) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    // 404 도 「살아 있음」이다(D-74). 실제 whisper.cpp 서버는 `/models` 가 없을 수 있다.
    StatusCode::NOT_FOUND.into_response()
}

// ---- 릴레이 ----

pub struct TestRelay {
    pub url: String,
    pub db: Arc<Db>,
    pub state: AppState,
    /// 저절로 쓰지 않는다. 시험이 `flush` 를 부른다.
    pub usage: Arc<UsageRecorder>,
    /// `token` 이 기기를 만드는 계정.
    account: String,
    dir: tempfile::TempDir,
    served: Served,
}

pub struct RelayOptions {
    pub settings: SessionSettings,
    pub timing: HealthTiming,
}

impl Default for RelayOptions {
    fn default() -> Self {
        Self {
            settings: SessionSettings::default(),
            timing: HealthTiming {
                up_every: Duration::from_millis(100),
                down_every: Duration::from_millis(50),
                timeout: Duration::from_secs(2),
            },
        }
    }
}

impl TestRelay {
    pub fn start(yaml: &str) -> Self {
        Self::start_with(yaml, RelayOptions::default())
    }

    pub fn start_with(yaml: &str, options: RelayOptions) -> Self {
        let dir = tempfile::tempdir().unwrap();
        super::write_relay_yaml(dir.path(), yaml);
        let data = dir.path().to_owned();
        let (tx, rx) = std::sync::mpsc::channel();
        let served = Served::start(move || {
            // `Server::open` 은 세션 설정과 상태 확인 간격이 기본값이라, 시험의 값을 주려고 릴레이만 따로 연다.
            let db = Arc::new(Db::open_in(&data).unwrap());
            let usage = Arc::new(UsageRecorder::new(db.clone()));
            let relay = RelayStore::open(
                &data.join("relay"),
                Arc::new(DbAuth(db.clone())),
                options.settings,
                options.timing,
                usage.clone(),
            )
            .unwrap();
            let loaded = relay.state();
            assert!(
                matches!(loaded, RelayState::Ready | RelayState::Empty),
                "{loaded:?}"
            );
            let state = relay.app().clone();
            let server = Server {
                db: db.clone(),
                relay: Some(Arc::new(relay)),
                usage: usage.clone(),
                options: super::options(&data, "sync,relay"),
            };
            tx.send((db, state, usage)).unwrap();
            server.device_router()
        });
        let (db, state, usage) = rx.recv().unwrap();
        let account = db
            .create_account("acct", true, talkloft_sync_server::now_ms())
            .unwrap();
        Self {
            url: served.url.clone(),
            db,
            state,
            usage,
            account,
            dir,
            served,
        }
    }

    /// 새 릴레이 기기 `name` 의 토큰.
    pub fn token(&self, name: &str) -> String {
        self.db
            .create_relay_device(&self.account, name, talkloft_sync_server::now_ms())
            .unwrap()
            .1
    }

    /// 새 계정의 동기화 기기 `device_id` 의 토큰. 기기 ID 는 기기가 고르는 값이라 계정끼리 같을 수 있다.
    pub fn token_of_new_account(&self, device_id: &str) -> String {
        let now = talkloft_sync_server::now_ms();
        let invite = NewInvite {
            account_name: "",
            note: "",
            relay_enabled: true,
            ttl_ms: 60_000,
        };
        let (_, code) = self.db.create_invite(now, &invite).unwrap();
        self.db
            .redeem_invite(&code, device_id, device_id, now)
            .unwrap()
            .device_token
    }

    /// 토큰의 주인: (계정 ID, 기기 ID).
    pub fn owner(&self, token: &str) -> (String, String) {
        let who = self
            .db
            .authenticate_relay(token, talkloft_sync_server::now_ms())
            .unwrap()
            .unwrap();
        (who.account_id, who.device_id)
    }

    pub fn revoke(&self, token: &str) {
        let (account, device) = self.owner(token);
        self.db
            .revoke(&account, &device, talkloft_sync_server::now_ms())
            .unwrap();
    }

    pub fn data_dir(&self) -> &std::path::Path {
        self.dir.path()
    }

    pub fn client(&self, token: &str) -> Client {
        Client {
            url: self.url.clone(),
            token: token.to_owned(),
            http: reqwest::Client::new(),
        }
    }

    /// 상태 확인이 업스트림 `id` 를 `status` 로 볼 때까지 기다린다.
    pub async fn wait_status(&self, id: &str, status: talkloft_relay_proto::UpstreamStatus) {
        for _ in 0..200 {
            let found = self
                .state
                .upstreams()
                .info()
                .into_iter()
                .find(|u| u.id == id)
                .map(|u| u.status);
            if found == Some(status) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("upstream {id} never became {status:?}");
    }
}

/// 업스트림 하나씩을 가리키는 `relay.yaml`.
pub fn yaml(stt: &[(&str, &FakeUpstream)], llm: &[(&str, &FakeUpstream)]) -> String {
    let mut out = String::from("stt:\n");
    for (id, fake) in stt {
        out.push_str(&format!(
            "  - id: {id}\n    type: openai_compatible\n    base_url: {}\n    model: fake-whisper\n    timeout_ms: 3000\n",
            fake.base_url()
        ));
    }
    out.push_str("llm:\n");
    for (id, fake) in llm {
        out.push_str(&format!(
            "  - id: {id}\n    type: openai_compatible\n    base_url: {}\n    model: fake-llm\n    timeout_ms: 3000\n",
            fake.base_url()
        ));
    }
    out
}

// ---- 기기 쪽 ----

pub fn bundle() -> Bundle {
    Bundle {
        profile: serde_json::from_value(json!({ "id": "coding" })).unwrap(),
        dictionary: serde_json::from_value(json!({
            "vocabulary": ["React", "useEffect"],
            "replacements": [{ "match": "리액트", "to": "React" }],
        }))
        .unwrap(),
        language: talkloft_config::packs::default_layer().clone(),
        prompts: BundlePrompts::default(),
        stt: BundleStt {
            use_vocabulary: true,
        },
        llm: BundleLlm { budget_ms: 3500 },
        selected_text: None,
    }
}

pub fn open_request(bundle: &Bundle) -> OpenSession {
    OpenSession {
        protocol: PROTOCOL_VERSION,
        bundle: bundle.to_wire(),
        utterance: UtteranceMeta {
            profile_id: Some("coding".into()),
            app_id: Some("com.example.editor".into()),
            language: Some("ko".into()),
            started_at_ms: 1_764_000_000_000,
        },
    }
}

/// 1초짜리 조각 하나의 Opus 본문.
pub fn opus_chunk(seconds: f32) -> Vec<u8> {
    let n = (16_000.0 * seconds) as usize;
    let pcm: Vec<f32> = (0..n)
        .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 16_000.0).sin() * 0.2)
        .collect();
    talkloft_opus::encode(&pcm, talkloft_opus::Kbps::DEFAULT).unwrap()
}

pub struct Client {
    pub url: String,
    pub token: String,
    pub http: reqwest::Client,
}

/// 응답 하나(상태와 JSON 본문).
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub body: Value,
    pub text: String,
}

impl Reply {
    pub fn error(&self) -> &str {
        self.body["error"].as_str().unwrap_or("")
    }
}

impl Client {
    pub async fn send(&self, request: reqwest::RequestBuilder) -> Reply {
        let response = request.bearer_auth(&self.token).send().await.unwrap();
        let status = response.status().as_u16();
        let text = response.text().await.unwrap();
        let body = serde_json::from_str(&text).unwrap_or(Value::Null);
        Reply { status, body, text }
    }

    pub async fn post_json(&self, path: &str, body: &impl serde::Serialize) -> Reply {
        self.send(self.http.post(format!("{}{path}", self.url)).json(body))
            .await
    }

    pub async fn get(&self, path: &str) -> Reply {
        self.send(self.http.get(format!("{}{path}", self.url)))
            .await
    }

    pub async fn open(&self, request: &OpenSession) -> Reply {
        self.post_json(path::SESSIONS, request).await
    }

    /// 세션을 열고 ID 를 돌려준다.
    pub async fn open_ok(&self, bundle: &Bundle) -> String {
        let reply = self.open(&open_request(bundle)).await;
        assert_eq!(reply.status, 201, "{reply:?}");
        reply.body["session_id"].as_str().unwrap().to_owned()
    }

    pub async fn chunk(&self, session: &str, n: u32, body: Vec<u8>) -> Reply {
        self.send(
            self.http
                .post(format!("{}{}", self.url, path::chunk(session, n)))
                .header(PROTOCOL_HEADER, PROTOCOL_VERSION.to_string())
                .header("content-type", CHUNK_CONTENT_TYPE)
                .body(body),
        )
        .await
    }

    /// 게이트웨이로 1초를 전사한다.
    pub async fn transcribe(&self) -> Reply {
        let wav = talkloft_llm::encode_wav(&vec![0.1f32; 16_000]);
        let file = reqwest::multipart::Part::bytes(wav).file_name("a.wav");
        let form = reqwest::multipart::Form::new().part("file", file);
        let url = format!("{}/v1/audio/transcriptions", self.url);
        self.send(self.http.post(url).multipart(form)).await
    }

    /// 게이트웨이로 정리한다.
    pub async fn chat(&self) -> Reply {
        let messages = json!([{ "role": "user", "content": "<TRANSCRIPT>abcd</TRANSCRIPT>" }]);
        self.post_json("/v1/chat/completions", &json!({ "messages": messages }))
            .await
    }

    pub async fn finish(&self, session: &str, chunks: u32) -> Reply {
        self.post_json(
            &path::finish(session),
            &FinishRequest {
                protocol: PROTOCOL_VERSION,
                release_age_ms: 5,
                chunks,
            },
        )
        .await
    }
}

/// 묶음 값을 바꾼 와이어 묶음.
pub fn wire(bundle: &Bundle) -> ConfigBundle {
    bundle.to_wire()
}
