//! 「음성 인식(STT) 방식」(D-55): 기본 방식 ↔ `stt.mode`, 원격 제공자 만들기·칸별 쓰기, 키 사용, 화면 단계 오류, 자기
//! 방식 프로필 목록, 프로필 방식 칸, API 키 칸, 연결 확인(가짜 서버), 「정리 방식」의 주소 판정.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use talkloft_config::Platform;
use talkloft_config::settings::Settings;
use talkloft_engine::supervisor::SupervisorOptions;
use talkloft_runtime::secrets::MemorySecretStore;
use talkloft_runtime::settings::Edit;
use talkloft_runtime::{Paths, Runtime, RuntimeOptions, Secrets, SettingsSource};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::settings_screen::profiles::{ProfileEdit, profile_change};
use crate::settings_screen::{Saved, ScreenView, api_key_status, save, screen_view};

fn start(root: &Path) -> Runtime {
    start_with(root, Arc::new(MemorySecretStore::new()))
}

fn start_with(root: &Path, keys: Arc<MemorySecretStore>) -> Runtime {
    Runtime::start(RuntimeOptions {
        paths: Paths::new(root.join("data")),
        platform: Platform::MacOs,
        secrets: Secrets::new(keys, |_| None::<OsString>),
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

fn edit(runtime: &Runtime, edit: SpeechEdit) -> Saved {
    let loaded = runtime.stored_settings().unwrap();
    let change = match speech_change(&edit, &loaded) {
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

fn profile(runtime: &Runtime, edit: ProfileEdit) -> Saved {
    let loaded = runtime.stored_settings().unwrap();
    let change = match profile_change(&edit, &loaded, Platform::MacOs) {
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

fn saved(result: Saved) -> ScreenView {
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

fn stt_doc(settings: &Settings) -> serde_json::Map<String, Value> {
    settings
        .config
        .get("stt")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn server(runtime: &Runtime, base_url: &str) -> ScreenView {
    saved(edit(
        runtime,
        SpeechEdit::SetServer {
            base_url: base_url.into(),
            model: "whisper-large-v3-turbo".into(),
        },
    ))
}

// --- 기본 방식 ------------------------------------------------------------------------------------

#[test]
fn a_new_settings_db_is_local_only_without_a_remote_server() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let speech = view(&runtime).speech;
    assert_eq!(speech.mode, SpeechMode::Local);
    assert!(!speech.mode_stored);
    assert!(speech.remote.is_none());
    assert!(speech.profiles.is_empty());
}

/// 원격 서버가 없을 때 원격 방식을 고르면 저장하지 않고 칸 옆에 알린다(화면 단계 오류).
#[test]
fn remote_modes_need_a_saved_server_first() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    for mode in [SpeechMode::RemoteFirst, SpeechMode::RemoteOnly] {
        let errors = rejected(edit(&runtime, SpeechEdit::SetMode { mode }));
        assert_eq!(errors[0].path, "stt.mode");
        assert_eq!(errors[0].message, NO_REMOTE_SERVER);
    }
    assert_eq!(stored(&runtime), before);
}

/// 「이 기기만」은 `stt.mode` 를 지운다(내장 기본값을 사용자 값으로 굳히지 않는다). 나머지는 값으로 쓴다.
#[test]
fn the_default_mode_writes_or_removes_stt_mode() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    server(&runtime, "http://100.64.0.10:8080/v1");
    for (mode, stored_value) in [
        (SpeechMode::RemoteFirst, Some("remote_first")),
        (SpeechMode::RemoteOnly, Some("remote_only")),
        (SpeechMode::Local, None),
    ] {
        let v = saved(edit(&runtime, SpeechEdit::SetMode { mode }));
        assert_eq!(v.speech.mode, mode);
        assert_eq!(
            stt_doc(&stored(&runtime))
                .get("mode")
                .and_then(Value::as_str),
            stored_value
        );
        assert_eq!(v.speech.mode_stored, stored_value.is_some());
    }
}

// --- 원격 서버 칸 ----------------------------------------------------------------------------------

/// 처음엔 주소와 모델을 한 쓰기로 저장해 `stt.providers.remote` 를 만들고 `stt.remote` 를 쓴다.
#[test]
fn the_first_server_save_creates_the_remote_provider_and_stt_remote() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let v = server(&runtime, "http://100.64.0.10:8080/v1");
    let remote = v.speech.remote.expect("원격 제공자");
    assert_eq!(remote.id, "remote");
    assert_eq!(
        remote.base_url.as_deref(),
        Some("http://100.64.0.10:8080/v1")
    );
    assert_eq!(remote.model.as_deref(), Some("whisper-large-v3-turbo"));
    assert_eq!(remote.host.as_deref(), Some("100.64.0.10"));
    assert!(!remote.loopback);
    // 화면이 만든 제공자는 `vocabulary` 를 적지 않아 용어를 싣지 않는다(D-55).
    assert!(!remote.vocabulary);
    assert_eq!(remote.key, None);
    let stt = stt_doc(&stored(&runtime));
    assert_eq!(stt["remote"], "remote");
    assert_eq!(
        stt["providers"]["remote"],
        json!({ "type": "openai_compatible", "base_url": "http://100.64.0.10:8080/v1", "model": "whisper-large-v3-turbo" })
    );
    assert!(!stt.contains_key("mode"), "방식은 따로 고른다");
}

/// 그 이름의 제공자가 이미 있으면(가져온 것) `remote-2` 부터 번호를 붙인다.
#[test]
fn an_existing_provider_named_remote_gets_a_numbered_id() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    runtime
        .write_settings(Edit::Screen(Change::SetKey {
            path: KeyPath::parse("stt.providers.remote"),
            value: json!({ "type": "transcribe_cpp", "model": "whisper-small" }),
        }))
        .unwrap();
    let v = server(&runtime, "http://127.0.0.1:18178/v1");
    let remote = v.speech.remote.unwrap();
    assert_eq!(remote.id, "remote-2");
    assert!(remote.loopback);
    assert_eq!(stt_doc(&stored(&runtime))["remote"], "remote-2");
}

/// 원격 제공자가 있으면 칸마다 따로 저장하고, 가져온 다른 ID 의 제공자면 그 ID 의 값을 고친다.
#[test]
fn later_saves_write_only_their_field_of_the_stt_remote_provider() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    runtime
        .write_settings(Edit::Screen(Change::Batch(vec![
            Change::SetKey {
                path: KeyPath::parse("stt.providers.gpu"),
                value: json!({ "type": "openai_compatible", "base_url": "http://gpu-box.local:8080/v1", "model": "large", "timeout_ms": 8000 }),
            },
            Change::SetKey {
                path: KeyPath::parse("stt.remote"),
                value: json!("gpu"),
            },
        ])))
        .unwrap();
    saved(edit(
        &runtime,
        SpeechEdit::SetBaseUrl {
            base_url: "http://100.64.0.10:8080/v1".into(),
        },
    ));
    let v = saved(edit(
        &runtime,
        SpeechEdit::SetModel {
            model: " small ".into(),
        },
    ));
    let gpu = &stt_doc(&stored(&runtime))["providers"]["gpu"];
    assert_eq!(
        gpu,
        &json!({ "type": "openai_compatible", "base_url": "http://100.64.0.10:8080/v1", "model": "small", "timeout_ms": 8000 })
    );
    assert_eq!(v.speech.remote.unwrap().id, "gpu");
    assert!(
        !stt_doc(&stored(&runtime))["providers"]
            .as_object()
            .unwrap()
            .contains_key("remote")
    );
}

#[test]
fn bad_addresses_and_empty_models_are_refused_next_to_their_field() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let before = stored(&runtime);
    for (base_url, model, field) in [
        ("ftp://x/v1", "m", "stt.providers.remote.base_url"),
        ("  ", "m", "stt.providers.remote.base_url"),
        ("http://x/v1", " ", "stt.providers.remote.model"),
    ] {
        let errors = rejected(edit(
            &runtime,
            SpeechEdit::SetServer {
                base_url: base_url.into(),
                model: model.into(),
            },
        ));
        assert_eq!(errors[0].path, field, "{base_url} {model}");
    }
    // 원격 제공자 없이 칸 하나만 저장하지 않는다.
    let errors = rejected(edit(
        &runtime,
        SpeechEdit::SetBaseUrl {
            base_url: "http://x/v1".into(),
        },
    ));
    assert_eq!(errors[0].path, "stt.remote");
    assert_eq!(stored(&runtime), before);
}

/// 「키 사용」은 `api_key` 참조만 쓰고 지운다. 키는 API 키 절에서 넣는다 — 그 절에 `remote-stt` 칸이 생긴다.
#[test]
fn use_key_toggles_only_the_reference_and_adds_an_api_key_field() {
    let dir = tempfile::tempdir().unwrap();
    let keys = Arc::new(MemorySecretStore::new());
    let runtime = start_with(dir.path(), Arc::clone(&keys));
    server(&runtime, "https://stt.example.com/v1");
    let v = saved(edit(&runtime, SpeechEdit::SetUseKey { on: true }));
    assert_eq!(v.speech.remote.unwrap().key.as_deref(), Some(REMOTE_KEY));
    assert_eq!(
        stt_doc(&stored(&runtime))["providers"]["remote"]["api_key"],
        "keychain:remote-stt"
    );
    let config = runtime.stored_settings().unwrap().set.clone();
    let listed = api_key_status(&config, runtime.secrets());
    let remote = listed
        .iter()
        .find(|k| k.name == REMOTE_KEY)
        .expect("API 키 절에 remote-stt 칸");
    assert_eq!(remote.providers, ["remote"]);
    assert_eq!(remote.state, crate::settings_screen::KeyState::Missing);

    let v = saved(edit(&runtime, SpeechEdit::SetUseKey { on: false }));
    assert_eq!(v.speech.remote.unwrap().key, None);
    assert!(
        !stt_doc(&stored(&runtime))["providers"]["remote"]
            .as_object()
            .unwrap()
            .contains_key("api_key")
    );
    let config = runtime.stored_settings().unwrap().set.clone();
    assert!(
        api_key_status(&config, runtime.secrets())
            .iter()
            .all(|k| k.name != REMOTE_KEY)
    );
}

// --- 자기 방식 프로필 ---------------------------------------------------------------------------------

/// 프로필의 방식: 「기본 방식 따름」은 지우고, 「이 기기만」도 값으로 쓴다. 원격 서버 없이 원격 방식은 화면 단계 오류다.
/// 자기 방식을 가진 프로필은 기본 방식 칸 아래 목록에 보인다.
#[test]
fn profile_modes_are_stored_and_listed_under_the_default_mode() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let errors = rejected(profile(
        &runtime,
        ProfileEdit::SetSttMode {
            id: "messenger".into(),
            mode: Some(SpeechMode::RemoteFirst),
        },
    ));
    assert_eq!(errors[0].path, "stt.mode");
    assert_eq!(
        errors[0].message,
        crate::settings_screen::profiles::NO_REMOTE_SERVER
    );
    // 「이 기기만」은 원격 서버 없이도 된다.
    let v = saved(profile(
        &runtime,
        ProfileEdit::SetSttMode {
            id: "messenger".into(),
            mode: Some(SpeechMode::Local),
        },
    ));
    assert_eq!(
        v.speech.profiles,
        [ProfileSpeechView {
            id: "messenger".into(),
            name: "메신저".into(),
            name_is_default: true,
            mode: SpeechMode::Local
        }]
    );

    server(&runtime, "http://127.0.0.1:18178/v1");
    let v = saved(profile(
        &runtime,
        ProfileEdit::SetSttMode {
            id: "messenger".into(),
            mode: Some(SpeechMode::RemoteOnly),
        },
    ));
    let messenger = v
        .profiles
        .profiles
        .iter()
        .find(|p| p.id == "messenger")
        .unwrap();
    assert_eq!(messenger.stt.mode, Some(SpeechMode::RemoteOnly));
    assert_eq!(messenger.stt.effective_mode, SpeechMode::RemoteOnly);
    let body = |runtime: &Runtime| {
        stored(runtime)
            .profiles
            .items
            .iter()
            .find(|e| e.key == "messenger")
            .unwrap()
            .body
            .clone()
    };
    assert_eq!(body(&runtime)["stt"]["mode"], "remote_only");

    let v = saved(profile(
        &runtime,
        ProfileEdit::SetSttMode {
            id: "messenger".into(),
            mode: None,
        },
    ));
    assert!(v.speech.profiles.is_empty());
    assert!(
        body(&runtime).get("stt").is_none(),
        "비게 된 부모 맵도 지운다"
    );
    let messenger = v
        .profiles
        .profiles
        .iter()
        .find(|p| p.id == "messenger")
        .unwrap();
    assert_eq!(messenger.stt.mode, None);
    assert_eq!(messenger.stt.effective_mode, SpeechMode::Local);
}

/// 기본 방식이 원격이면 이 기기 방식 프로필은 녹음할 때 모델을 올린다(앱이 올려 두지 않는다).
#[test]
fn a_local_profile_under_a_remote_default_loads_its_model_when_recording() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    server(&runtime, "http://127.0.0.1:18178/v1");
    let loads = |v: &ScreenView, id: &str| {
        v.profiles
            .profiles
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .stt
            .loads_another_model
    };
    let v = view(&runtime);
    assert!(
        !loads(&v, "messenger"),
        "기본 모델을 따르고 기본 방식이 이 기기다"
    );
    let v = saved(edit(
        &runtime,
        SpeechEdit::SetMode {
            mode: SpeechMode::RemoteFirst,
        },
    ));
    assert!(!loads(&v, "messenger"), "기본 방식(원격 먼저)을 따른다");
    let v = saved(profile(
        &runtime,
        ProfileEdit::SetSttMode {
            id: "messenger".into(),
            mode: Some(SpeechMode::Local),
        },
    ));
    assert!(loads(&v, "messenger"));
}

// --- 연결 확인 -------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn the_connection_check_uses_the_saved_settings_and_classifies_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let set = runtime.stored_settings().unwrap().set;
    assert_eq!(check_remote(&set, None).await, RemoteCheck::NotConfigured);

    for (status, expected) in [
        (200, None),
        (401, Some(RemoteCheck::AuthFailed { status: 401 })),
        (404, Some(RemoteCheck::NotFound)),
        (503, Some(RemoteCheck::ServerError { status: 503 })),
    ] {
        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/audio/transcriptions"))
            .respond_with(ResponseTemplate::new(status).set_body_json(json!({ "text": "" })))
            .mount(&mock)
            .await;
        server(&runtime, &format!("{}/v1", mock.uri()));
        let set = runtime.stored_settings().unwrap().set;
        let result = check_remote(&set, None).await;
        match expected {
            None => assert!(
                matches!(result, RemoteCheck::Connected { .. }),
                "{result:?}"
            ),
            Some(expected) => assert_eq!(result, expected),
        }
        assert_eq!(mock.received_requests().await.unwrap().len(), 1);
    }

    // 키 사용을 켰는데 키가 없으면 보내지 않는다.
    saved(edit(&runtime, SpeechEdit::SetUseKey { on: true }));
    let set = runtime.stored_settings().unwrap().set;
    assert_eq!(check_remote(&set, None).await, RemoteCheck::MissingKey);
}

// --- 「정리 방식」의 주소 판정 ----------------------------------------------------------------------------

/// 메모리 경고는 자체 서버 주소가 루프백일 때만, 루프백이 아니면 「받아쓴 텍스트가 <호스트>로 전송된다」(D-55).
#[test]
fn the_cleanup_view_tells_a_loopback_server_from_a_remote_one() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let llm = view(&runtime).llm;
    assert!(llm.local_loopback, "기본 주소는 localhost 다");
    assert_eq!(llm.local_host.as_deref(), Some("localhost"));
    runtime
        .write_settings(Edit::Screen(Change::SetKey {
            path: KeyPath::parse("llm.providers.local.base_url"),
            value: json!("http://100.64.0.10:11434/v1"),
        }))
        .unwrap();
    let llm = view(&runtime).llm;
    assert!(!llm.local_loopback);
    assert_eq!(llm.local_host.as_deref(), Some("100.64.0.10"));
}

#[test]
fn the_remote_view_debug_hides_the_address() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let v = server(&runtime, "http://user:CANARY@gpu-box.local:8080/v1");
    let debug = format!("{:?}", v.speech);
    assert!(
        !debug.contains("CANARY") && !debug.contains("gpu-box"),
        "{debug}"
    );
}

// --- 클라우드 원격과 프로필 원격 (D-73 작업 D·H) -------------------------------------------------------

/// 가져오기 등으로 기기 `stt.remote` 가 클라우드면 원격 방식을 저장할 수 있고, 그 키가 API 키 절에 나오고, 연결 확인이
/// 그 회사의 요청 꼴로 간다(가짜 서버). 「내 서버」 칸(주소·모델)은 그 꼴만 보이므로 비어 있다(클라우드 칸은 작업 F).
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_stt_remote_can_be_used_listed_and_checked() {
    let dir = tempfile::tempdir().unwrap();
    let keys = Arc::new(MemorySecretStore::new());
    let runtime = start_with(dir.path(), Arc::clone(&keys));
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/listen"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({ "results": { "channels": [ { "alternatives": [ { "transcript": "" } ] } ] } }),
        ))
        .mount(&mock)
        .await;
    let set_key = |dotted: &str, value: Value| talkloft_config::settings::Change::SetKey {
        path: talkloft_config::KeyPath::parse(dotted),
        value,
    };
    runtime
        .write_settings(Edit::Screen(talkloft_config::settings::Change::Batch(vec![
            set_key(
                "stt.providers.dg",
                json!({ "type": "deepgram", "base_url": format!("{}/v1", mock.uri()), "api_key": "keychain:dg" }),
            ),
            set_key("stt.remote", json!("dg")),
        ])))
        .unwrap();

    saved(edit(
        &runtime,
        SpeechEdit::SetMode {
            mode: SpeechMode::RemoteFirst,
        },
    ));
    assert_eq!(stt_doc(&stored(&runtime))["mode"], "remote_first");
    assert!(
        view(&runtime).speech.remote.is_none(),
        "내 서버 칸은 비어 있다"
    );

    let set = runtime.stored_settings().unwrap().set;
    let listed = api_key_status(&set, runtime.secrets());
    let dg = listed
        .iter()
        .find(|k| k.name == "dg")
        .expect("API 키 절에 dg 칸");
    assert_eq!(dg.providers, ["dg"]);

    assert_eq!(check_remote(&set, None).await, RemoteCheck::MissingKey);
    assert!(mock.received_requests().await.unwrap().is_empty());
    let key = Some(talkloft_llm::SecretString::from("dg-test-key"));
    assert!(matches!(
        check_remote(&set, key).await,
        RemoteCheck::Connected { .. }
    ));
    let requests = mock.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].headers.get("authorization").unwrap(),
        "Token dg-test-key"
    );
}

/// 원격을 쓰는 프로필이 가리키는 원격(프로필 `stt.remote`)의 키도 API 키 절에 나온다. 원격을 쓰지 않는 프로필의 원격은
/// 나오지 않는다(키를 읽지 않는다).
#[test]
fn profile_remote_keys_are_listed_only_when_their_profile_uses_remote() {
    use talkloft_config::{ConfigSet, FileKind, Sources};
    let config = "version: 1\nstt:\n  providers:\n    local: { type: transcribe_cpp, model: qwen3-asr-1.7b }\n    dg: { type: deepgram, api_key: 'keychain:dg' }\n    el: { type: elevenlabs, api_key: 'keychain:el' }\nllm:\n  chain: []\n";
    let profiles = "version: 1\nprofiles:\n  - id: cloud\n    stt: { mode: remote_only, remote: dg }\n  - id: idle\n    stt: { remote: el }\n";
    let set = ConfigSet::from_sources(
        &Sources::new("/cfg")
            .with(FileKind::Config, config)
            .with(FileKind::Profiles, profiles)
            .with(FileKind::Dictionary, "version: 1\n"),
        Platform::MacOs,
    )
    .unwrap()
    .value;
    let secrets = Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>);
    let names: Vec<String> = api_key_status(&set, &secrets)
        .into_iter()
        .map(|k| k.name)
        .collect();
    assert!(names.contains(&"dg".to_owned()), "{names:?}");
    assert!(!names.contains(&"el".to_owned()), "{names:?}");
}
