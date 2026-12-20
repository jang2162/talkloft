//! 「정리 방식(LLM)」: 방식 ↔ `llm.chain`, 칸 저장(쓰기 경로·검증 오류), 화면 값, 메모리 판정, 찾기·키 확인(가짜 서버).

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use talkloft_config::settings::{Change, PartValue, Settings};
use talkloft_config::{KeyPath, Platform};
use talkloft_engine::supervisor::SupervisorOptions;
use talkloft_runtime::secrets::MemorySecretStore;
use talkloft_runtime::settings::Edit;
use talkloft_runtime::{Paths, Runtime, RuntimeOptions, Secrets, SettingsSource};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::model_setup::DeviceSpec;
use crate::settings_screen::{
    FieldError, Saved, ScreenEdit, ScreenField, ScreenView, change_for, save, screen_view,
};

fn start(root: &Path) -> Runtime {
    Runtime::start(RuntimeOptions {
        paths: Paths::new(root.join("data")),
        platform: Platform::MacOs,
        secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
        resource_dir: None,
        engine: SupervisorOptions::default(),
        settings: SettingsSource::Database,
    })
    .unwrap()
    .0
}

fn stored(runtime: &Runtime) -> Settings {
    runtime.stored_settings().unwrap().settings
}

fn view(runtime: &Runtime) -> ScreenView {
    screen_view(&runtime.stored_settings().unwrap())
}

fn edit(runtime: &Runtime, edit: ScreenEdit) -> Saved {
    let loaded = runtime.stored_settings().unwrap();
    let change = match change_for(&edit, &loaded, Platform::MacOs) {
        Ok(change) => change,
        Err(errors) => return Saved::Rejected { errors },
    };
    save(
        |e| runtime.write_settings(e),
        Edit::Screen(change),
        || Ok(view(runtime)),
    )
    .unwrap()
}

fn saved_view(result: Saved) -> ScreenView {
    match result {
        Saved::Saved { view, .. } => *view,
        Saved::Rejected { errors } => panic!("저장하지 않았다: {errors:?}"),
    }
}

fn rejected(result: Saved) -> Vec<FieldError> {
    match result {
        Saved::Rejected { errors } => errors,
        Saved::Saved { .. } => panic!("저장했다"),
    }
}

/// `before` 에서 `dotted` 키 하나만 `value` 로 바꾼 저장값.
fn with_key(before: &Settings, dotted: &str, value: Value) -> Settings {
    let mut expected = before.clone();
    expected
        .apply(&Change::SetKey {
            path: KeyPath::parse(dotted),
            value,
        })
        .unwrap();
    expected
}

fn write_key(runtime: &Runtime, dotted: &str, value: Value) {
    runtime
        .write_settings(Edit::Screen(Change::SetKey {
            path: KeyPath::parse(dotted),
            value,
        }))
        .unwrap();
}

// --- 방식 ↔ llm.chain (D-48 표) ---------------------------------------------------------------------

#[test]
fn each_method_is_one_chain_and_back() {
    let table = [
        (LlmMethod::ApiThenLocal, vec!["anthropic-fast", "local"]),
        (LlmMethod::LocalOnly, vec!["local"]),
        (LlmMethod::ApiOnly, vec!["anthropic-fast"]),
        (LlmMethod::NoLlm, vec![]),
    ];
    for (method, chain) in table {
        let chain: Vec<String> = chain.into_iter().map(str::to_owned).collect();
        assert_eq!(method.chain(), chain, "{method:?}");
        assert_eq!(LlmMethod::of_chain(&chain), Some(method), "{chain:?}");
    }
}

#[test]
fn any_other_chain_is_custom() {
    for chain in [
        vec!["local", "anthropic-fast"],
        vec!["openai-fast"],
        vec!["anthropic-fast", "local", "openai-fast"],
        vec!["local", "local"],
    ] {
        let chain: Vec<String> = chain.into_iter().map(str::to_owned).collect();
        assert_eq!(LlmMethod::of_chain(&chain), None, "{chain:?}");
    }
}

#[test]
fn a_new_settings_db_shows_the_default_method_and_both_providers() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let llm = view(&runtime).llm;
    assert_eq!(llm.method, Some(LlmMethod::ApiThenLocal));
    assert!(llm.api_defined && llm.local_defined);
    assert_eq!(llm.api_model.as_deref(), Some("claude-haiku-5-5"));
    assert_eq!(llm.api_key.as_deref(), Some("anthropic"));
    assert!(!llm.api_key_env);
    assert_eq!(
        llm.local_base_url.as_deref(),
        Some("http://localhost:11434/v1")
    );
    assert_eq!(llm.local_model.as_deref(), Some("gemma4:e4b"));
    // 기본 `ai_coding` 은 자기 체인 `[local]` 을 가진다(D-48).
    assert_eq!(
        llm.profiles,
        [ProfileLlmView {
            id: "ai_coding".into(),
            name: "AI 코딩 도구".into(),
            name_is_default: true,
            cleanup: true,
            chain: Some(vec!["local".into()]),
        }]
    );
}

#[test]
fn picking_a_method_writes_only_the_chain() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    for method in [
        LlmMethod::LocalOnly,
        LlmMethod::ApiOnly,
        LlmMethod::NoLlm,
        LlmMethod::ApiThenLocal,
    ] {
        let before = stored(&runtime);
        let after = saved_view(edit(&runtime, ScreenEdit::SetLlmMethod { method }));
        assert_eq!(after.llm.method, Some(method));
        assert_eq!(
            stored(&runtime),
            with_key(&before, "llm.chain", json!(method.chain())),
            "{method:?}"
        );
        // 실행 중 구성도 바뀐다(다음 발화부터).
        assert_eq!(runtime.assembly().config().config.llm.chain, method.chain());
    }
}

#[test]
fn an_imported_chain_shows_as_custom_until_a_method_is_picked() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    write_key(&runtime, "llm.chain", json!(["local", "anthropic-fast"]));
    let llm = view(&runtime).llm;
    assert_eq!(llm.method, None);
    assert_eq!(llm.chain, ["local", "anthropic-fast"]);
    // 보기만 해서는 바뀌지 않는다. 고르면 그 방식이다.
    let after = saved_view(edit(
        &runtime,
        ScreenEdit::SetLlmMethod {
            method: LlmMethod::LocalOnly,
        },
    ));
    assert_eq!(after.llm.method, Some(LlmMethod::LocalOnly));
}

// --- 칸 저장 -----------------------------------------------------------------------------------------

#[test]
fn provider_fields_write_only_their_own_key() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let cases = [
        (
            ScreenEdit::SetApiModel {
                model: "  claude-sonnet-5-5 ".into(),
            },
            API_MODEL_KEY,
            json!("claude-sonnet-5-5"),
        ),
        (
            ScreenEdit::SetLocalBaseUrl {
                base_url: "http://localhost:1234/v1".into(),
            },
            LOCAL_BASE_URL_KEY,
            json!("http://localhost:1234/v1"),
        ),
        (
            ScreenEdit::SetLocalModel {
                model: "qwen3:8b".into(),
            },
            LOCAL_MODEL_KEY,
            json!("qwen3:8b"),
        ),
    ];
    for (screen_edit, key, value) in cases {
        let before = stored(&runtime);
        saved_view(edit(&runtime, screen_edit));
        assert_eq!(stored(&runtime), with_key(&before, key, value), "{key}");
    }
    let assembly = runtime.assembly();
    let providers = &assembly.config().config.llm.providers;
    assert_eq!(providers["anthropic-fast"].model, "claude-sonnet-5-5");
    assert_eq!(
        providers["local"].base_url.as_deref(),
        Some("http://localhost:1234/v1")
    );
    assert_eq!(providers["local"].model, "qwen3:8b");
    // 다른 필드는 그대로다(effort·reasoning_effort·timeout_ms 는 화면에 없다).
    assert_eq!(providers["anthropic-fast"].timeout_ms, Some(2000));
    assert!(providers["local"].reasoning_effort.is_some());
}

#[test]
fn empty_or_unusable_values_are_refused_next_to_their_field() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    let cases = [
        (
            ScreenEdit::SetApiModel { model: "  ".into() },
            API_MODEL_KEY,
        ),
        (
            ScreenEdit::SetLocalModel { model: "".into() },
            LOCAL_MODEL_KEY,
        ),
        (
            ScreenEdit::SetLocalBaseUrl {
                base_url: "localhost:11434/v1".into(),
            },
            LOCAL_BASE_URL_KEY,
        ),
        (
            ScreenEdit::SetLocalBaseUrl {
                base_url: " ".into(),
            },
            LOCAL_BASE_URL_KEY,
        ),
    ];
    for (screen_edit, key) in cases {
        let errors = rejected(edit(&runtime, screen_edit));
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(
            (errors[0].part.as_str(), errors[0].path.as_str()),
            ("config", key)
        );
        assert!(!errors[0].message.is_empty());
    }
    assert_eq!(stored(&runtime), before);
}

#[test]
fn the_default_model_button_writes_the_default_model_as_a_value() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    saved_view(edit(
        &runtime,
        ScreenEdit::SetApiModel {
            model: "claude-sonnet-5-5".into(),
        },
    ));
    let before = stored(&runtime);
    let after = saved_view(edit(
        &runtime,
        ScreenEdit::Reset {
            field: ScreenField::ApiModel,
        },
    ));
    assert_eq!(after.llm.api_model.as_deref(), Some(DEFAULT_API_MODEL));
    assert_eq!(
        stored(&runtime),
        with_key(&before, API_MODEL_KEY, json!(DEFAULT_API_MODEL))
    );
}

#[test]
fn a_missing_provider_is_refused_by_validation_with_its_key_path() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    // 가져오기로 `anthropic-fast` 를 뺀 설정(체인도 로컬만).
    let mut config = stored(&runtime).config;
    let llm = config.get_mut("llm").unwrap().as_object_mut().unwrap();
    llm.insert("chain".into(), json!(["local"]));
    llm.get_mut("providers")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("anthropic-fast");
    runtime
        .write_settings(Edit::Import(Change::ReplaceParts(vec![PartValue::Config(
            config,
        )])))
        .unwrap();
    let llm_view = view(&runtime).llm;
    assert!(!llm_view.api_defined);
    assert_eq!(llm_view.api_model, None);

    let before = stored(&runtime);
    // 「API만」은 없는 제공자를 가리킨다.
    let errors = rejected(edit(
        &runtime,
        ScreenEdit::SetLlmMethod {
            method: LlmMethod::ApiOnly,
        },
    ));
    assert!(
        errors
            .iter()
            .any(|e| e.part == "config" && e.path.starts_with("llm.chain")),
        "{errors:?}"
    );
    // 모델 칸만으로는 제공자 정의(type)가 생기지 않는다.
    let errors = rejected(edit(
        &runtime,
        ScreenEdit::SetApiModel {
            model: "claude-haiku-5-5".into(),
        },
    ));
    assert!(
        errors.iter().any(|e| e.path.starts_with("llm.providers")),
        "{errors:?}"
    );
    assert_eq!(stored(&runtime), before);
}

#[test]
fn profiles_with_their_own_chain_or_without_cleanup_are_listed() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let file = dir.path().join("profiles.yaml");
    std::fs::write(
        &file,
        "version: 1\nprofiles:\n  - id: messenger\n    name: 메신저\n    llm: { enabled: false, style: casual }\n  - id: notes\n    name: 메모\n    llm: { chain: [anthropic-fast] }\n",
    )
    .unwrap();
    let imported = crate::settings_screen::prepare_import(
        std::slice::from_ref(&file),
        true,
        &stored(&runtime),
        Platform::MacOs,
    )
    .unwrap();
    runtime
        .write_settings(Edit::Import(imported.change))
        .unwrap();

    let profiles = view(&runtime).llm.profiles;
    let ids: Vec<_> = profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["ai_coding", "messenger", "notes"]);
    let messenger = &profiles[1];
    assert!(!messenger.cleanup);
    assert_eq!(messenger.name, "메신저");
    assert_eq!(messenger.chain, None);
    assert_eq!(profiles[2].name, "메모");
    assert_eq!(profiles[2].chain, Some(vec!["anthropic-fast".to_owned()]));
}

#[test]
fn the_view_debug_hides_the_local_server_address() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    write_key(
        &runtime,
        LOCAL_BASE_URL_KEY,
        json!("http://user:hunter2@localhost:11434/v1"),
    );
    let printed = format!("{:?}", view(&runtime));
    assert!(!printed.contains("hunter2"), "{printed}");
    assert!(!printed.contains("11434"), "{printed}");
}

// --- 메모리 판정 (D-46) --------------------------------------------------------------------------------

const GIB: u64 = 1024 * 1024 * 1024;

fn spec(os: &'static str, ram: Option<u64>) -> DeviceSpec {
    DeviceSpec {
        os,
        arch: "aarch64",
        ram_bytes: ram,
        nvidia_vram_bytes: None,
    }
}

#[test]
fn memory_below_24_gib_on_macos_is_flagged() {
    assert_eq!(
        below_llm_recommended(&spec("macos", Some(16 * GIB))),
        Some(true)
    );
    assert_eq!(
        below_llm_recommended(&spec("macos", Some(24 * GIB - 1))),
        Some(true)
    );
    assert_eq!(
        below_llm_recommended(&spec("macos", Some(24 * GIB))),
        Some(false)
    );
    assert_eq!(
        below_llm_recommended(&spec("macos", Some(48 * GIB))),
        Some(false)
    );
    // 읽지 못했거나 macOS 가 아니면 판정하지 않는다(Windows 사양은 정하지 않았다, D-46).
    assert_eq!(below_llm_recommended(&spec("macos", None)), None);
    assert_eq!(below_llm_recommended(&spec("windows", Some(8 * GIB))), None);
}

// --- 찾기·모델 목록 (가짜 서버) ---------------------------------------------------------------------------

async fn models_server(models: &[&str]) -> MockServer {
    let server = MockServer::start().await;
    let data: Vec<Value> = models.iter().map(|id| json!({ "id": id })).collect();
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": data })))
        .mount(&server)
        .await;
    server
}

fn dead_address() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    format!(
        "http://127.0.0.1:{}/v1",
        listener.local_addr().unwrap().port()
    )
}

#[tokio::test]
async fn finding_reports_each_candidate_in_order() {
    let server = models_server(&["gemma4:e4b", "nomic-embed-text"]).await;
    let up = format!("{}/v1", server.uri());
    let down = dead_address();
    let probes = probe_servers(
        &[("Ollama", down.as_str()), ("LM Studio", up.as_str())],
        Duration::from_secs(2),
    )
    .await;
    assert_eq!(
        probes,
        [
            LocalServerProbe {
                name: "Ollama".into(),
                base_url: down.clone(),
                result: ModelList::Failed {
                    reason: ModelListFailure::Connect
                },
            },
            LocalServerProbe {
                name: "LM Studio".into(),
                base_url: up.clone(),
                result: ModelList::Listed {
                    models: vec!["gemma4:e4b".into(), "nomic-embed-text".into()]
                },
            },
        ]
    );
}

#[tokio::test]
async fn nothing_found_when_no_candidate_answers() {
    let (a, b) = (dead_address(), dead_address());
    let probes = probe_servers(
        &[("A", a.as_str()), ("B", b.as_str())],
        Duration::from_secs(2),
    )
    .await;
    assert!(
        probes
            .iter()
            .all(|p| matches!(p.result, ModelList::Failed { .. })),
        "{probes:?}"
    );
}

#[tokio::test]
async fn a_server_that_is_not_openai_compatible_is_named_so() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>"))
        .mount(&server)
        .await;
    assert_eq!(
        model_list(&format!("{}/v1", server.uri()), Duration::from_secs(2)).await,
        ModelList::Failed {
            reason: ModelListFailure::NotOpenAiCompatible
        }
    );
    assert_eq!(
        model_list("localhost/v1", Duration::from_secs(2)).await,
        ModelList::Failed {
            reason: ModelListFailure::InvalidUrl
        }
    );
}

#[test]
fn the_candidates_are_ollama_and_lm_studio() {
    let urls: Vec<_> = LOCAL_SERVER_CANDIDATES.iter().map(|(_, u)| *u).collect();
    assert_eq!(
        urls,
        ["http://localhost:11434/v1", "http://localhost:1234/v1"]
    );
    assert_eq!(LIST_MODELS_TIMEOUT, Duration::from_secs(2));
}

// --- API 키 확인 (가짜 Anthropic) --------------------------------------------------------------------

fn anthropic_at(server: &MockServer) -> LlmProviderConfig {
    LlmProviderConfig {
        kind: LlmProviderType::Anthropic,
        base_url: Some(format!("{}/v1", server.uri())),
        model: "claude-haiku-5-5".into(),
        api_key: Some(SecretRef::Keychain("anthropic".into())),
        timeout_ms: Some(2000),
        effort: None,
        reasoning_effort: None,
    }
}

async fn messages_server(response: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(response)
        .mount(&server)
        .await;
    server
}

fn key() -> SecretString {
    SecretString::from("sk-ant-test-key")
}

#[tokio::test]
async fn key_check_tells_valid_bad_key_missing_model_and_no_network_apart() {
    let ok = json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-haiku-5-5",
        "content": [{ "type": "text", "text": "키 확인 문장입니다." }],
        "stop_reason": "end_turn", "usage": { "input_tokens": 9, "output_tokens": 5 }
    });
    let cases = [
        (
            ResponseTemplate::new(200).set_body_json(ok),
            KeyCheck::Valid,
        ),
        (ResponseTemplate::new(401), KeyCheck::InvalidKey),
        (ResponseTemplate::new(403), KeyCheck::InvalidKey),
        (
            ResponseTemplate::new(404),
            KeyCheck::ModelNotFound {
                model: "claude-haiku-5-5".into(),
            },
        ),
        (
            ResponseTemplate::new(529),
            KeyCheck::Failed {
                detail: "http 529".into(),
            },
        ),
    ];
    for (response, expected) in cases {
        let server = messages_server(response).await;
        let config = anthropic_at(&server);
        let check = check_api_key(Some(&config), key(), Duration::from_secs(5)).await;
        assert_eq!(check, expected);
        // 요청은 한 번, 그 키로 갔다.
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].headers.get("x-api-key").unwrap(),
            "sk-ant-test-key"
        );
    }

    let slow = messages_server(ResponseTemplate::new(200).set_delay(Duration::from_secs(5))).await;
    let config = anthropic_at(&slow);
    assert_eq!(
        check_api_key(Some(&config), key(), Duration::from_millis(200)).await,
        KeyCheck::Unreachable
    );
    let mut config = anthropic_at(&slow);
    config.base_url = Some(dead_address());
    assert_eq!(
        check_api_key(Some(&config), key(), Duration::from_secs(2)).await,
        KeyCheck::Unreachable
    );
}

#[tokio::test]
async fn key_check_without_an_anthropic_provider_sends_nothing() {
    assert_eq!(
        check_api_key(None, key(), Duration::from_secs(1)).await,
        KeyCheck::NotConfigured
    );
    let server = messages_server(ResponseTemplate::new(200)).await;
    let mut config = anthropic_at(&server);
    config.kind = LlmProviderType::OpenaiCompatible;
    assert_eq!(
        check_api_key(Some(&config), key(), Duration::from_secs(1)).await,
        KeyCheck::NotConfigured
    );
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[test]
fn an_output_problem_still_means_the_key_works() {
    assert_eq!(
        key_check_of(Err(ProviderError::invalid_output("truncated")), "m"),
        KeyCheck::Valid
    );
    assert_eq!(
        key_check_of(Err(ProviderError::unavailable("connect failed")), "m"),
        KeyCheck::Unreachable
    );
}

// --- 키 확인 뒤 저장 (onboarding.md 「정리 방식(LLM)」: 실패해도 키는 저장한다) ------------------------------

/// `keychain:anthropic` 에 넣는 `store`. 넣은 뒤 그 키를 읽어 돌려준다.
fn memory_store(
    secrets: &Secrets,
) -> impl FnOnce(SecretString) -> std::future::Ready<Result<(), String>> + '_ {
    move |key| {
        std::future::ready(
            secrets
                .set_api_key("anthropic", key)
                .map_err(|e| e.to_string()),
        )
    }
}

fn stored_key(secrets: &Secrets) -> Option<String> {
    use secrecy::ExposeSecret;
    secrets
        .resolve(&SecretRef::Keychain("anthropic".into()), "")
        .ok()
        .map(|k| k.expose_secret().to_owned())
}

fn memory_secrets() -> Secrets {
    Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>)
}

#[tokio::test]
async fn the_key_is_stored_whatever_the_check_says() {
    let bad_key = messages_server(ResponseTemplate::new(401)).await;
    let slow = messages_server(ResponseTemplate::new(200).set_delay(Duration::from_secs(5))).await;
    let mut offline = anthropic_at(&slow);
    offline.base_url = Some(dead_address());
    let cases = [
        (anthropic_at(&bad_key), KeyCheck::InvalidKey),
        (anthropic_at(&slow), KeyCheck::Unreachable),
        (offline, KeyCheck::Unreachable),
    ];
    for (config, expected) in cases {
        let secrets = memory_secrets();
        let (check, ()) = check_then_store(
            Ok(Some(config)),
            key(),
            Duration::from_millis(300),
            memory_store(&secrets),
        )
        .await
        .unwrap();
        assert_eq!(check, expected);
        assert_eq!(stored_key(&secrets).as_deref(), Some("sk-ant-test-key"));
    }
    // 제공자가 없어 확인하지 못해도 저장한다.
    let secrets = memory_secrets();
    let (check, ()) = check_then_store(Ok(None), key(), SHORT, memory_store(&secrets))
        .await
        .unwrap();
    assert_eq!(check, KeyCheck::NotConfigured);
    assert_eq!(stored_key(&secrets).as_deref(), Some("sk-ant-test-key"));
}

const SHORT: Duration = Duration::from_secs(2);

#[tokio::test]
async fn unreadable_settings_store_the_key_without_sending_a_check() {
    let server = messages_server(ResponseTemplate::new(200)).await;
    let secrets = memory_secrets();
    let (check, ()) = check_then_store(Err(()), key(), SHORT, memory_store(&secrets))
        .await
        .unwrap();
    assert_eq!(check, KeyCheck::SettingsUnreadable);
    assert_eq!(stored_key(&secrets).as_deref(), Some("sk-ant-test-key"));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_failed_store_is_the_only_error() {
    let server = messages_server(ResponseTemplate::new(401)).await;
    let result: Result<(KeyCheck, ()), &str> =
        check_then_store(Ok(Some(anthropic_at(&server))), key(), SHORT, |_| {
            std::future::ready(Err("keychain locked"))
        })
        .await;
    assert_eq!(result, Err("keychain locked"));
}

/// 키 확인 요청은 고정 문장 하나다(받아쓴 내용·사용자 값이 실리지 않는다).
#[tokio::test]
async fn the_key_check_sends_a_fixed_sentence() {
    let server = messages_server(ResponseTemplate::new(401)).await;
    check_api_key(Some(&anthropic_at(&server)), key(), SHORT).await;
    let requests = server.received_requests().await.unwrap();
    let body: Value = requests[0].body_json().unwrap();
    assert_eq!(
        body["system"],
        json!("받아쓴 문장의 띄어쓰기와 문장 부호만 고쳐 그대로 돌려준다.")
    );
    assert_eq!(
        body["messages"],
        json!([{ "role": "user", "content": "키 확인 문장입니다" }])
    );
    assert_eq!(body["model"], json!("claude-haiku-5-5"));
}

// --- 설치 안내 링크 ----------------------------------------------------------------------------------

#[test]
fn install_links_open_only_two_fixed_addresses() {
    assert_eq!(
        LocalServerInstall::Ollama.url(),
        "https://ollama.com/download"
    );
    assert_eq!(LocalServerInstall::LmStudio.url(), "https://lmstudio.ai");
    // 화면은 서버 이름만 넘긴다. 주소를 넘기면 읽지 못한다.
    let picked: LocalServerInstall = serde_json::from_value(json!("lm_studio")).unwrap();
    assert_eq!(picked, LocalServerInstall::LmStudio);
    assert!(serde_json::from_value::<LocalServerInstall>(json!("https://example.com")).is_err());
}
