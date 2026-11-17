//! 조립 시험: 임시 데이터 폴더(설정 DB 포함)와 가짜 키 저장소로 실제 타입의 구성을 만든다. 모델·네트워크·키체인을
//! 쓰지 않는다.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use secrecy::SecretString;
use serde_json::{Value, json};
use talkloft_config::settings::Change;
use talkloft_config::{KeyPath, Platform};
use talkloft_engine::supervisor::SupervisorOptions;
use talkloft_store::SettingsStore;

use crate::secrets::{MemorySecretStore, SecretError, SecretStore};
use crate::settings::Edit;
use crate::*;

const CANARY: &str = "sk-ant-CANARY-runtime-9b3e";

fn options(root: &Path, store: Arc<MemorySecretStore>) -> RuntimeOptions {
    RuntimeOptions {
        paths: Paths::new(root.join("data")),
        platform: Platform::MacOs,
        secrets: Secrets::new(store, |name| {
            (name == "TALKLOFT_TEST_OPENAI").then(|| OsString::from(CANARY))
        }),
        resource_dir: None,
        engine: SupervisorOptions::default(),
        settings: SettingsSource::Database,
    }
}

fn set_key(path: &str, value: Value) -> Change {
    Change::SetKey {
        path: KeyPath::parse(path),
        value,
    }
}

/// 설정 DB의 기기 설정 키 하나를 쓰기 경로로 바꾼다(설정 화면 한 칸과 같다).
fn edit_settings(root: &Path, path: &str, value: Value) {
    write_change(root, set_key(path, value));
}

fn write_change(root: &Path, change: Change) {
    let (runtime, _) = Runtime::start(options(root, Arc::new(MemorySecretStore::new()))).unwrap();
    runtime.write_settings(Edit::Import(change)).unwrap();
}

/// 검증을 거치지 않고 `config` 문서 행을 바꾼다(다른 판 실행 파일이 쓴 값·손상 흉내).
fn put_raw_config(root: &Path, edit: impl FnOnce(&mut serde_json::Map<String, Value>)) {
    let path = root.join("data/settings.db");
    let mut store = SettingsStore::open_existing(&path).unwrap();
    let mut config: serde_json::Map<String, Value> = store
        .read_all()
        .unwrap()
        .documents
        .iter()
        .find(|d| d.name == "config")
        .map(|d| serde_json::from_str(d.body.expose()).unwrap())
        .unwrap_or_default();
    edit(&mut config);
    let device = fs::read_to_string(root.join("data/device_id")).unwrap();
    store
        .write(device.trim().parse().unwrap(), |w| {
            w.put_document("config", &Value::Object(config).to_string())
        })
        .unwrap();
}

fn names(chain: &talkloft_core::LlmChain) -> Vec<(String, Option<Duration>)> {
    chain
        .entries()
        .iter()
        .map(|e| (e.provider.id().to_owned(), e.timeout))
        .collect()
}

#[test]
fn first_start_creates_config_store_and_device() {
    let dir = tempfile::tempdir().unwrap();

    let (runtime, report) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();

    assert!(report.settings_created);
    assert!(dir.path().join("data/settings.db").is_file());
    assert!(
        !dir.path().join("config").exists(),
        "설정 폴더는 만들지 않는다"
    );
    assert!(dir.path().join("data/talkloft.db").is_file());
    let id = fs::read_to_string(dir.path().join("data/device_id")).unwrap();
    assert_eq!(id.trim(), runtime.device_id().to_string());
    let store = runtime.store().lock().unwrap();
    assert!(store.get_device(&runtime.device_id()).unwrap().is_some());
}

#[test]
fn second_start_reuses_files_and_device() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(MemorySecretStore::new());
    let (first, _) = Runtime::start(options(dir.path(), Arc::clone(&store))).unwrap();
    let first_id = first.device_id();
    drop(first);
    let rows = || {
        SettingsStore::open_read_only(dir.path().join("data/settings.db"))
            .unwrap()
            .read_all()
            .unwrap()
    };
    let before = rows();

    let (second, report) = Runtime::start(options(dir.path(), store)).unwrap();

    assert!(!report.settings_created);
    assert_eq!(second.device_id(), first_id);
    assert_eq!(rows(), before);
}

#[test]
fn invalid_config_at_start_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    put_raw_config(dir.path(), |config| {
        config.insert("stt".into(), json!({ "default": "missing" }));
    });

    let result = Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new())));

    assert!(
        matches!(&result, Err(RuntimeError::Settings(u)) if u.kind == settings::UnreadableKind::Invalid),
        "{result:?}"
    );
}

#[test]
fn default_chain_uses_provider_and_global_timeouts_and_budget() {
    let dir = tempfile::tempdir().unwrap();
    // 전역 기본값과 제공자별 값이 달라야 어느 쪽을 썼는지 가려진다.
    edit_settings(dir.path(), "llm.timeout_ms", json!(1500));
    edit_settings(dir.path(), "llm.budget_ms", json!(3200));

    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    let chain = runtime.assembly().profile_llm_chain(None).unwrap();

    assert_eq!(
        names(&chain),
        vec![
            ("anthropic-fast".into(), Some(Duration::from_millis(2000))),
            ("local".into(), Some(Duration::from_millis(1500))),
        ]
    );
    assert_eq!(chain.budget(), Duration::from_millis(3200));
}

#[test]
fn profile_chain_and_stt_settings_follow_the_profile() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    let assembly = runtime.assembly();
    let config = assembly.config();
    let ai_coding = config.profiles.get("ai_coding").unwrap();
    let messenger = config.profiles.get("messenger").unwrap();

    assert_eq!(
        names(&assembly.profile_llm_chain(Some(ai_coding)).unwrap()),
        vec![("local".into(), Some(Duration::from_millis(2000)))]
    );
    assert_eq!(
        names(&assembly.profile_llm_chain(Some(messenger)).unwrap())
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>(),
        vec!["anthropic-fast", "local"]
    );
    assert_eq!(assembly.stt_provider_name(Some(ai_coding)), "local");
    let settings = assembly.stt_settings(None);
    assert_eq!(settings.language.as_deref(), Some("ko"));
    assert_eq!(settings.vocabulary.expose(), &config.dictionary.vocabulary);
    assert!(!settings.vocabulary.expose().is_empty());
}

#[test]
fn vocabulary_is_dropped_when_use_vocabulary_is_off() {
    let dir = tempfile::tempdir().unwrap();
    edit_settings(dir.path(), "stt.use_vocabulary", json!(false));

    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();

    assert!(
        runtime
            .assembly()
            .stt_settings(None)
            .vocabulary
            .expose()
            .is_empty()
    );
}

#[test]
fn missing_key_is_reported_and_only_referenced_keys_are_read() {
    /// 읽은 이름을 남기는 저장소.
    #[derive(Default)]
    struct Recording(Mutex<Vec<String>>);
    impl SecretStore for Recording {
        fn get(&self, name: &str) -> Result<Option<SecretString>, secrets::StoreError> {
            self.0.lock().unwrap().push(name.to_owned());
            Ok(None)
        }
        fn set(&self, _: &str, _: &SecretString) -> Result<(), secrets::StoreError> {
            Ok(())
        }
        fn delete(&self, _: &str) -> Result<bool, secrets::StoreError> {
            Ok(false)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let recording = Arc::new(Recording::default());
    let mut options = options(dir.path(), Arc::new(MemorySecretStore::new()));
    options.secrets = Secrets::new(Arc::clone(&recording) as Arc<dyn SecretStore>, |_| None);

    let (runtime, report) = Runtime::start(options).unwrap();

    // 기본 설정: 체인은 anthropic-fast(keychain:anthropic)·local(키 없음). openai-fast 는 정의만 있다.
    assert_eq!(*recording.0.lock().unwrap(), vec!["anthropic".to_owned()]);
    assert_eq!(
        report.key_problems,
        vec![KeyProblem {
            provider: "anthropic-fast".into(),
            error: SecretError::MissingKeychain {
                name: "anthropic".into()
            },
        }]
    );
    // 키가 없어도 제공자는 만들어져 체인에 남는다(호출 때 Auth → 다음 제공자).
    assert!(runtime.assembly().llm_provider("anthropic-fast").is_some());
    assert!(runtime.assembly().llm_provider("openai-fast").is_none());
}

/// 프로필의 `command_chain`(명령 방식, D-20)에만 든 제공자도 미리 만들고 키 문제를 시작 보고에 싣는다.
#[test]
fn command_chain_providers_are_prebuilt_and_their_key_problems_reported() {
    let dir = tempfile::tempdir().unwrap();
    let mut profiles = talkloft_config::settings::initial_settings(Platform::MacOs).profiles;
    let messenger = profiles
        .items
        .iter_mut()
        .find(|e| e.key == "messenger")
        .unwrap();
    assert_eq!(messenger.body["llm"], json!({ "style": "casual" }));
    messenger.body.insert(
        "llm".into(),
        json!({ "style": "casual", "command_chain": ["openai-fast"] }),
    );
    write_change(
        dir.path(),
        Change::ReplaceParts(vec![talkloft_config::settings::PartValue::Profiles(
            profiles,
        )]),
    );

    let (runtime, report) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();

    assert!(runtime.assembly().llm_provider("openai-fast").is_some());
    // 명령 방식 체인: 프로필 `command_chain` → 프로필 `chain` → `llm.chain`.
    let assembly = runtime.assembly();
    let config = assembly.config();
    let chain_names = |profile: Option<&talkloft_config::Profile>| {
        names(&assembly.profile_command_chain(profile).unwrap())
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        chain_names(config.profiles.get("messenger")),
        vec!["openai-fast"]
    );
    assert_eq!(chain_names(config.profiles.get("ai_coding")), vec!["local"]);
    assert_eq!(chain_names(None), vec!["anthropic-fast", "local"]);
    assert!(
        report.key_problems.contains(&KeyProblem {
            provider: "openai-fast".into(),
            error: SecretError::MissingKeychain {
                name: "openai".into()
            },
        }),
        "{:?}",
        report.key_problems
    );
}

#[test]
fn unreferenced_provider_is_built_on_demand() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();

    let chain = runtime
        .assembly()
        .llm_chain(&["openai-fast".to_owned()])
        .unwrap();

    assert_eq!(names(&chain)[0].0, "openai-fast");
    assert!(matches!(
        runtime.assembly().llm_chain(&["nope".to_owned()]),
        Err(AssemblyError::UnknownLlmProvider(name)) if name == "nope"
    ));
}

#[test]
fn reload_applies_valid_changes_and_keeps_the_previous_assembly_on_errors() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(MemorySecretStore::new());
    let (runtime, report) = Runtime::start(options(dir.path(), Arc::clone(&store))).unwrap();
    assert_eq!(report.key_problems.len(), 1);
    let before = runtime.assembly();

    // 설정 창에서 키를 넣고 다시 읽으면 새 구성이 키를 갖는다.
    runtime
        .secrets()
        .set_api_key("anthropic", SecretString::from(CANARY.to_owned()))
        .unwrap();
    let outcome = runtime.reload();
    assert!(outcome.applied);
    assert!(outcome.key_problems.is_empty());
    assert!(!Arc::ptr_eq(&before, &runtime.assembly()));

    // 다른 판 실행 파일이 검증을 거치지 않고 쓴 틀린 값: 다시 읽어도 이전 구성을 그대로 쓴다.
    let good = runtime.assembly();
    put_raw_config(dir.path(), |config| {
        config.insert("llm".into(), json!({ "chain": ["ghost"] }));
    });
    let outcome = runtime.reload();
    assert!(!outcome.applied);
    assert!(outcome.diagnostics.has_errors());
    assert!(Arc::ptr_eq(&good, &runtime.assembly()));
}

#[test]
fn writes_replace_the_running_assembly_and_failed_writes_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    let before = runtime.assembly();

    let written = runtime
        .write_settings(Edit::Screen(set_key("vad.pause_ms", json!(321))))
        .unwrap();
    assert!(written.outcome.applied);
    assert_eq!(runtime.assembly().config().config.vad.pause_ms, 321);
    // 진행 중인 발화가 들고 있는 구성은 그대로다(다음 발화부터 새 구성).
    assert_eq!(before.config().config.vad.pause_ms, 400);

    let current = runtime.assembly();
    let error = runtime
        .write_settings(Edit::Screen(set_key("stt.default", json!("ghost"))))
        .unwrap_err();
    assert!(matches!(
        error,
        SettingsWriteError::Write(settings::WriteError::Invalid(_))
    ));
    assert!(Arc::ptr_eq(&current, &runtime.assembly()));
    // 자기 쓰기로는 다시 읽지 않는다.
    assert!(runtime.poll_settings().is_none());
}

#[test]
fn another_processes_commit_is_picked_up_by_polling() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    assert!(runtime.poll_settings().is_none());

    // CLI(`talkloft settings import`)가 다른 연결로 쓴다.
    let mut cli = SettingsStore::open_existing(dir.path().join("data/settings.db")).unwrap();
    settings::write(
        &mut cli,
        runtime.device_id(),
        Platform::MacOs,
        Edit::Import(set_key("vad.pause_ms", json!(280))),
    )
    .unwrap();

    let outcome = runtime.poll_settings().expect("다른 연결이 커밋했다");
    assert!(outcome.applied, "{:?}", outcome.diagnostics);
    assert_eq!(runtime.assembly().config().config.vad.pause_ms, 280);
    assert!(runtime.poll_settings().is_none());
}

#[test]
fn stored_settings_and_change_records_are_read_through_the_runtime() {
    // 3차(설정 화면·첫 실행 안내)가 쓰는 읽기: 지금 저장된 값, 변경 기록 목록과 한 건, 새로 만들었는지.
    let dir = tempfile::tempdir().unwrap();
    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    assert!(runtime.settings_created());
    assert_eq!(
        runtime.stored_settings().unwrap().settings,
        talkloft_config::settings::initial_settings(Platform::MacOs)
    );
    assert!(runtime.settings_changes(10).unwrap().is_empty());

    let record = runtime
        .write_settings(Edit::Import(Change::AddTerm("Tauri".into())))
        .unwrap()
        .written
        .change
        .unwrap();
    runtime
        .write_settings(Edit::Screen(set_key("vad.pause_ms", json!(321))))
        .unwrap();
    let stored = runtime.stored_settings().unwrap();
    assert!(
        stored
            .settings
            .dictionary
            .vocabulary
            .contains(&"Tauri".to_owned())
    );
    assert_eq!(stored.set.config.vad.pause_ms, 321);
    let changes = runtime.settings_changes(10).unwrap();
    assert_eq!(
        changes.iter().map(|c| c.id).collect::<Vec<_>>(),
        [record.id],
        "화면 쓰기는 기록에 없다"
    );
    assert_eq!(
        runtime.settings_change(&record.id).unwrap().unwrap().kinds,
        ["dictionary"]
    );
    let missing: talkloft_store::SettingsChangeId = "01JBBBBBBBBBBBBBBBBBBBBBBB".parse().unwrap();
    assert!(runtime.settings_change(&missing).unwrap().is_none());

    // 다른 연결이 쓴 값도 감시를 기다리지 않고 지금 저장된 값으로 보인다.
    let mut cli = SettingsStore::open_existing(dir.path().join("data/settings.db")).unwrap();
    settings::write(
        &mut cli,
        runtime.device_id(),
        Platform::MacOs,
        Edit::Import(set_key("vad.pause_ms", json!(280))),
    )
    .unwrap();
    assert_eq!(
        runtime.stored_settings().unwrap().set.config.vad.pause_ms,
        280
    );
    assert_eq!(runtime.settings_changes(10).unwrap().len(), 2);
    drop(runtime);

    let (again, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    assert!(!again.settings_created());
}

#[test]
fn a_fixed_settings_runtime_has_no_database_and_no_write_path() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = options(dir.path(), Arc::new(MemorySecretStore::new()));
    let mut fixed = talkloft_config::settings::initial_settings(Platform::MacOs);
    fixed.apply(&set_key("vad.pause_ms", json!(333))).unwrap();
    options.settings = SettingsSource::Fixed(fixed);

    let (runtime, report) = Runtime::start(options).unwrap();

    assert!(!report.settings_created);
    assert!(
        !dir.path().join("data/settings.db").exists(),
        "설정 DB를 만들지 않는다"
    );
    assert_eq!(runtime.assembly().config().config.vad.pause_ms, 333);
    assert!(runtime.poll_settings().is_none());
    assert!(matches!(
        runtime.write_settings(Edit::Screen(set_key("vad.pause_ms", json!(1)))),
        Err(SettingsWriteError::NoDatabase)
    ));
    assert!(!runtime.settings_created());
    assert!(matches!(
        runtime.stored_settings(),
        Err(SettingsReadError::NoDatabase)
    ));
    assert!(matches!(
        runtime.settings_changes(10),
        Err(SettingsReadError::NoDatabase)
    ));
}

#[test]
fn stt_for_a_model_that_is_not_downloaded_fails_clearly() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();

    let error = runtime.load_stt("local").unwrap_err();

    assert!(
        matches!(&error, stt::SttError::NotDownloaded { model, .. } if model == "Qwen3-ASR-1.7B"),
        "{error:?}"
    );
}

#[test]
fn reloads_run_one_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    let runtime = Arc::new(runtime);

    // 다른 다시 읽기가 도는 중이다(잠금을 쥐고 있다).
    let held = runtime.reload_lock.lock().unwrap();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let other = {
        let runtime = Arc::clone(&runtime);
        std::thread::spawn(move || {
            let outcome = runtime.reload();
            done_tx.send(outcome.applied).unwrap();
        })
    };
    assert!(
        done_rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "앞 다시 읽기가 끝나기 전에 읽고 바꿔 넣으면 오래된 구성이 이길 수 있다"
    );
    drop(held);
    assert!(done_rx.recv_timeout(Duration::from_secs(10)).unwrap());
    other.join().unwrap();
}

#[test]
fn silero_without_a_model_file_refuses_to_open_the_microphone() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = options(dir.path(), Arc::new(MemorySecretStore::new()));
    // 개발 머신의 환경 변수·실행 파일 옆 모델을 피하려고 자원을 직접 비운다.
    options.resource_dir = None;
    // 처음 값에 기대지 않고 Silero 를 명시한다. 마이크를 열지 않는 것은 audio 가 장치보다 모델을 먼저 확인하기
    // 때문이다.
    edit_settings(dir.path(), "vad.backend", json!("silero"));
    let (runtime, _) = Runtime::start(options).unwrap();
    assert_eq!(
        runtime.assembly().config().config.vad.backend,
        talkloft_config::config_file::VadBackend::Silero
    );
    let resources = talkloft_audio::VadResources::default();

    let result = audio::open_capture(runtime.assembly().config(), &resources, None);

    assert!(matches!(
        result,
        Err(talkloft_audio::AudioError::MissingSileroModel)
    ));
}

// --- STT 시간 제한 (결정 7) ---

/// 이름만 다른 가짜 STT. `hang` 이면 끝나지 않는다(멈춘 엔진).
struct NamedStt {
    id: &'static str,
    hang: bool,
}

#[talkloft_core::async_trait]
impl talkloft_core::SttProvider for NamedStt {
    fn id(&self) -> &str {
        self.id
    }

    fn capabilities(&self) -> talkloft_core::SttCapabilities {
        talkloft_core::SttCapabilities::default()
    }

    async fn transcribe(
        &self,
        _req: talkloft_core::SttRequest,
        _cancel: talkloft_core::CancelToken,
    ) -> Result<talkloft_core::SttResult, talkloft_core::ProviderError> {
        if self.hang {
            std::future::pending::<()>().await;
        }
        Ok(talkloft_core::SttResult {
            text: talkloft_core::Sensitive::from(self.id),
            language: None,
            elapsed: Duration::ZERO,
            model: "fake".into(),
            revision: None,
            quant: None,
            sha256_prefix: None,
            device: None,
            vocabulary_echo_removed: false,
        })
    }
}

fn stt_timeout_config(root: &Path, local_ms: u32) {
    edit_settings(root, "stt.providers.local.timeout_ms", json!(local_ms));
}

#[test]
fn stt_timeout_is_the_provider_setting_or_a_finite_default() {
    let dir = tempfile::tempdir().unwrap();
    stt_timeout_config(dir.path(), 45_000);

    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    let assembly = runtime.assembly();

    assert_eq!(assembly.stt_timeout("local"), Duration::from_millis(45_000));
    // 값이 없는 제공자와 설정에 없는 이름(평가 도구가 따로 올린 것 등)은 runtime 기본값이다. 끝이 있어야 한다.
    assert_eq!(assembly.stt_timeout("local-whisper"), DEFAULT_STT_TIMEOUT);
    assert_eq!(assembly.stt_timeout("nope"), DEFAULT_STT_TIMEOUT);
    assert_eq!(DEFAULT_STT_TIMEOUT, Duration::from_secs(60));
}

/// 멈춘 STT 는 설정한 시간 뒤 시간 초과로 끝나고, 체인은 다음 칸으로 넘어간다.
#[tokio::test]
async fn stuck_stt_times_out_after_the_configured_time_and_the_chain_moves_on() {
    let dir = tempfile::tempdir().unwrap();
    stt_timeout_config(dir.path(), 50);
    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    let chain = runtime.assembly().stt_chain([
        Arc::new(NamedStt {
            id: "local",
            hang: true,
        }) as Arc<dyn talkloft_core::SttProvider>,
        Arc::new(NamedStt {
            id: "local-whisper",
            hang: false,
        }),
    ]);
    assert_eq!(
        chain
            .entries()
            .iter()
            .map(|e| e.timeout)
            .collect::<Vec<_>>(),
        vec![Some(Duration::from_millis(50)), Some(DEFAULT_STT_TIMEOUT)]
    );

    let req = talkloft_core::SttRequest {
        pcm: Arc::from(vec![0.0_f32; 160]),
        language: None,
        vocabulary: Vec::new(),
        context_terms: 0,
        context_prompt: None,
    };
    let started = std::time::Instant::now();
    let out = tokio::time::timeout(
        Duration::from_secs(10),
        chain.transcribe(&req, None, &talkloft_core::CancelToken::new()),
    )
    .await
    .expect("the stuck provider is cut off by its timeout");

    match &out.output {
        talkloft_core::SttOutput::Provider { provider, .. } => {
            assert_eq!(provider, "local-whisper")
        }
        other => panic!("expected the next provider's result, got {other:?}"),
    }
    assert_eq!(out.attempts[0].provider, "local");
    assert_eq!(out.attempts[0].outcome.as_str(), "timeout");
    assert!(started.elapsed() >= Duration::from_millis(50));
}

// --- LLM 준비 운전 (D-54) ---------------------------------------------------------------------------------

mod warm_up {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    /// `self-hosted`(키 없는 자체 서버, `server` 를 가리킴), `keyed`(같은 형식에 키), `anthropic-keyless`(키 없는
    /// `anthropic`), `anthropic-fast` 를 두고
    /// 기본 체인을 `chain` 으로 한 구성. 프로필은 `on`(체인 없음)·`off`(정리 꺼짐)·`api-first`(API 가 맨 앞).
    fn assembly(server: &MockServer, chain: &[&str]) -> Assembly {
        assembly_at(&format!("{}/v1", server.uri()), chain)
    }

    fn assembly_at(base_url: &str, chain: &[&str]) -> Assembly {
        let mut set = talkloft_config::settings::initial_settings(Platform::MacOs)
            .to_config_set(Platform::MacOs)
            .unwrap()
            .value;
        let llm = &mut set.config.llm;
        llm.providers.insert(
            "self-hosted".into(),
            serde_json::from_value(json!({
                "type": "openai_compatible", "base_url": base_url, "model": "gemma4:e4b"
            }))
            .unwrap(),
        );
        llm.providers.insert(
            "keyed".into(),
            serde_json::from_value(json!({
                "type": "openai_compatible", "base_url": base_url, "model": "gpt-x",
                "api_key": "env:TALKLOFT_TEST_OPENAI"
            }))
            .unwrap(),
        );
        // 키 없는 `anthropic`: 키가 없다고 자체 서버가 아니다(형식도 본다).
        llm.providers.insert(
            "anthropic-keyless".into(),
            serde_json::from_value(json!({
                "type": "anthropic", "base_url": base_url, "model": "claude-x"
            }))
            .unwrap(),
        );
        llm.chain = chain.iter().map(|&c| c.to_owned()).collect();
        set.profiles.profiles = vec![
            serde_json::from_value(json!({ "id": "on" })).unwrap(),
            serde_json::from_value(json!({ "id": "off", "llm": { "enabled": false } })).unwrap(),
            serde_json::from_value(
                json!({ "id": "api-first", "llm": { "chain": ["anthropic-fast", "self-hosted"] } }),
            )
            .unwrap(),
        ];
        let secrets = Secrets::new(Arc::new(MemorySecretStore::new()), |name| {
            (name == "TALKLOFT_TEST_OPENAI").then(|| OsString::from(CANARY))
        });
        Assembly::build(Arc::new(set), &secrets).unwrap()
    }

    fn profile<'a>(assembly: &'a Assembly, id: &str) -> Option<&'a talkloft_config::Profile> {
        assembly
            .config()
            .profiles
            .profiles
            .iter()
            .find(|p| p.id == id)
    }

    async fn mount(server: &MockServer, delay: Duration) {
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "choices": [] }))
                    .set_delay(delay),
            )
            .mount(server)
            .await;
    }

    async fn requests(server: &MockServer) -> usize {
        server.received_requests().await.unwrap().len()
    }

    /// 대상은 이번 발화의 체인 맨 앞 칸이 키 없는 `openai_compatible` 일 때뿐이다.
    #[tokio::test]
    async fn only_a_keyless_openai_compatible_provider_at_the_front_is_warmed() {
        let server = MockServer::start().await;
        let local_first = assembly(&server, &["self-hosted", "anthropic-fast"]);
        assert_eq!(local_first.warm_up_target(None), Some("self-hosted"));
        assert_eq!(
            local_first.warm_up_target(profile(&local_first, "on")),
            Some("self-hosted"),
            "체인이 없는 프로필은 기본 체인"
        );
        assert_eq!(
            local_first.warm_up_target(profile(&local_first, "api-first")),
            None,
            "프로필 체인의 맨 앞이 API"
        );
        assert_eq!(
            local_first.warm_up_target(profile(&local_first, "off")),
            None,
            "정리가 꺼진 프로필"
        );
        for chain in [
            &["anthropic-fast", "self-hosted"][..],
            &["keyed", "self-hosted"],
            &["anthropic-keyless", "self-hosted"],
            &[],
        ] {
            assert_eq!(
                assembly(&server, chain).warm_up_target(None),
                None,
                "{chain:?}"
            );
        }
    }

    /// 대상이 아니면 아무것도 보내지 않는다(API 맨 앞, 정리 꺼짐, 키 있는 자체 형식).
    #[tokio::test]
    async fn nothing_is_sent_when_there_is_no_target() {
        let server = MockServer::start().await;
        mount(&server, Duration::ZERO).await;
        let local_first = assembly(&server, &["self-hosted"]);
        assert!(local_first.warm_llm(profile(&local_first, "off")).is_none());
        assert!(
            local_first
                .warm_llm(profile(&local_first, "api-first"))
                .is_none()
        );
        assert!(assembly(&server, &["keyed"]).warm_llm(None).is_none());
        assert!(
            assembly(&server, &["anthropic-fast", "self-hosted"])
                .warm_llm(None)
                .is_none()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(requests(&server).await, 0);
    }

    /// tokio 런타임 밖에서 부르면 대상이어도 띄우지 않고(`None`) 패닉하지 않는다.
    #[test]
    fn outside_an_async_runtime_nothing_is_spawned() {
        let assembly = assembly_at("http://127.0.0.1:9/v1", &["self-hosted"]);
        assert_eq!(assembly.warm_up_target(None), Some("self-hosted"));
        assert!(assembly.warm_llm(None).is_none());
    }

    /// 같은 제공자의 준비 운전이 도는 동안 다시 불러도 겹쳐 보내지 않고, 끝나면 다시 보낸다.
    #[tokio::test]
    async fn a_running_warm_up_is_not_sent_twice() {
        let server = MockServer::start().await;
        mount(&server, Duration::from_millis(300)).await;
        let assembly = assembly(&server, &["self-hosted", "anthropic-fast"]);

        let first = assembly.warm_llm(None).expect("대상이다");
        assert!(assembly.warm_llm(None).is_none(), "진행 중");
        assert!(
            assembly.warm_llm(profile(&assembly, "on")).is_none(),
            "같은 제공자를 고르는 다른 프로필도"
        );
        first.await.unwrap();
        assert_eq!(requests(&server).await, 1);

        assembly
            .warm_llm(None)
            .expect("끝났으니 다시")
            .await
            .unwrap();
        assert_eq!(requests(&server).await, 2);
    }

    /// 돌고 있는 준비 운전을 기다릴 수 있고(D-60), 요청이 끝나면 기다림도 끝나고 진행 중 표시가 풀린다.
    #[tokio::test]
    async fn a_running_warm_up_can_be_awaited_until_its_request_ends() {
        let server = MockServer::start().await;
        mount(&server, Duration::from_millis(300)).await;
        let assembly = assembly(&server, &["self-hosted"]);
        assert!(
            assembly.warm_up_running("self-hosted").is_none(),
            "띄우기 전"
        );

        let task = assembly.warm_llm(None).expect("대상이다");
        let running = assembly.warm_up_running("self-hosted").expect("도는 중");
        assert!(!running.is_finished());
        assert!(assembly.warm_up_running("anthropic-fast").is_none());
        tokio::time::timeout(Duration::from_secs(5), running.finished())
            .await
            .expect("요청이 끝나면 끝난다");
        assert!(running.is_finished());
        task.await.unwrap();
        assert!(assembly.warm_up_running("self-hosted").is_none());
    }

    /// 준비 운전이 실패해도(서버 오류) 기다림은 끝난다 — 정리는 평소대로 간다(D-60).
    #[tokio::test]
    async fn a_failed_warm_up_also_ends_the_wait() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(500).set_delay(Duration::from_millis(100)))
            .mount(&server)
            .await;
        let assembly = assembly(&server, &["self-hosted"]);
        let task = assembly.warm_llm(None).expect("대상이다");
        let running = assembly.warm_up_running("self-hosted").expect("도는 중");
        tokio::time::timeout(Duration::from_secs(5), running.finished())
            .await
            .expect("실패해도 끝난다");
        task.await.unwrap();
        assert!(assembly.warm_up_running("self-hosted").is_none());
    }

    /// 시간 제한은 없지만(D-60) 끊으면 요청을 버리고 끝나며, 진행 중 표시도 풀려 다음 녹음이 다시 보낸다.
    #[tokio::test]
    async fn an_aborted_warm_up_ends_and_frees_the_provider() {
        let server = MockServer::start().await;
        mount(&server, Duration::from_secs(20)).await;
        let assembly = assembly(&server, &["self-hosted"]);

        let started = std::time::Instant::now();
        let task = assembly.warm_llm(None).unwrap();
        let running = assembly.warm_up_running("self-hosted").unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!running.is_finished(), "시간 제한 없이 아직 돈다");
        running.abort();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("끊으면 끝난다")
            .unwrap();
        assert!(running.is_finished());
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(assembly.warm_llm(None).is_some(), "풀렸으니 다시");
    }
}

// --- STT 방식과 경로 이름 (D-55) --------------------------------------------------------------------------

mod stt_routes {
    use talkloft_config::config_file::SttMode;
    use talkloft_config::{ConfigSet, FileKind, Sources};

    use super::*;

    /// 읽은 이름을 남기는 저장소.
    #[derive(Default)]
    struct Recording(Mutex<Vec<String>>);
    impl SecretStore for Recording {
        fn get(&self, name: &str) -> Result<Option<SecretString>, secrets::StoreError> {
            self.0.lock().unwrap().push(name.to_owned());
            Ok(None)
        }
        fn set(&self, _: &str, _: &SecretString) -> Result<(), secrets::StoreError> {
            Ok(())
        }
        fn delete(&self, _: &str) -> Result<bool, secrets::StoreError> {
            Ok(false)
        }
    }

    const PROVIDERS: &str = "  providers:\n    local: { type: transcribe_cpp, model: qwen3-asr-1.7b }\n    local-whisper: { type: transcribe_cpp, model: whisper-large-v3-turbo }\n    remote: { type: openai_compatible, base_url: 'http://127.0.0.1:18178/v1', model: whisper-large-v3-turbo, api_key: 'keychain:remote-stt' }\n";

    /// 기기 설정 `stt` 절의 앞부분(`mode`·`remote` 등)과 프로필 목록 본문으로 구성을 만든다. LLM 체인은 비운다(키를
    /// 읽지 않게).
    fn build(stt_head: &str, profiles: &str) -> (Assembly, Vec<String>) {
        let config = format!("version: 1\nstt:\n{stt_head}{PROVIDERS}llm:\n  chain: []\n");
        let profiles = format!("version: 1\nprofiles:\n{profiles}");
        let set = ConfigSet::from_sources(
            &Sources::new("/cfg")
                .with(FileKind::Config, config)
                .with(FileKind::Profiles, profiles)
                .with(FileKind::Dictionary, "version: 1\n"),
            Platform::MacOs,
        )
        .expect("시험 설정이 검증을 지난다")
        .value;
        let recording = Arc::new(Recording::default());
        let secrets = Secrets::new(Arc::clone(&recording) as Arc<dyn SecretStore>, |_| None);
        let assembly = Assembly::build(Arc::new(set), &secrets).unwrap();
        let read = recording.0.lock().unwrap().clone();
        (assembly, read)
    }

    fn profile<'a>(assembly: &'a Assembly, id: &str) -> &'a talkloft_config::Profile {
        assembly.config().profiles.get(id).unwrap()
    }

    const PROFILES: &str = "  - id: plain\n  - id: first\n    stt: { mode: remote_first }\n  - id: only\n    stt: { mode: remote_only }\n  - id: whisper-first\n    stt: { mode: remote_first, provider: local-whisper }\n  - id: forced-local\n    stt: { mode: local, provider: local-whisper }\n  - id: model-only\n    stt: { provider: local-whisper }\n";

    #[test]
    fn route_names_follow_the_profile_mode_then_the_device_mode() {
        let (a, _) = build("  remote: remote\n", PROFILES);
        // 기본 방식 local: 경로 이름은 이 기기 모델 ID 그대로(1단계와 같다).
        assert_eq!(a.stt_provider_name(None), "local");
        assert_eq!(a.default_stt_mode(), SttMode::Local);
        let name = |id| a.stt_provider_name(Some(profile(&a, id)));
        assert_eq!(name("plain"), "local");
        assert_eq!(name("first"), "remote>local");
        assert_eq!(name("only"), "remote");
        assert_eq!(name("whisper-first"), "remote>local-whisper");
        assert_eq!(name("forced-local"), "local-whisper");
        assert_eq!(name("model-only"), "local-whisper");

        // 기본 방식이 원격 먼저면 방식을 적지 않은 프로필도 따른다. `local` 을 적은 프로필은 덮어쓴다.
        let (a, _) = build("  mode: remote_first\n  remote: remote\n", PROFILES);
        assert_eq!(a.stt_provider_name(None), "remote>local");
        assert_eq!(a.default_stt_mode(), SttMode::RemoteFirst);
        let name = |id| a.stt_provider_name(Some(profile(&a, id)));
        assert_eq!(name("plain"), "remote>local");
        assert_eq!(name("model-only"), "remote>local-whisper");
        assert_eq!(name("forced-local"), "local-whisper");
        assert_eq!(name("only"), "remote");

        let (a, _) = build("  mode: remote_only\n  remote: remote\n", "  - id: plain\n");
        assert_eq!(a.stt_provider_name(None), "remote");
        assert_eq!(a.default_stt_mode(), SttMode::RemoteOnly);
    }

    /// 다른 구성에서 고른(같은 `id` 지만 STT 설정이 다른) 프로필은 이 기기 모델 이름으로 물러선다.
    #[test]
    fn a_profile_from_another_configuration_falls_back_to_its_local_model() {
        let (a, _) = build("  remote: remote\n", PROFILES);
        let mut stale = profile(&a, "first").clone();
        stale.stt.provider = Some("local-whisper".into());
        assert_eq!(a.stt_provider_name(Some(&stale)), "local-whisper");
    }

    #[test]
    fn route_names_resolve_to_slots() {
        let (a, _) = build("  remote: remote\n", "  - id: plain\n");
        assert_eq!(a.stt_route("local"), Some(SttRoute::Local("local".into())));
        assert_eq!(
            a.stt_route("remote"),
            Some(SttRoute::RemoteOnly("remote".into()))
        );
        assert_eq!(
            a.stt_route("remote>local-whisper"),
            Some(SttRoute::RemoteFirst {
                remote: "remote".into(),
                local: "local-whisper".into()
            })
        );
        assert_eq!(a.stt_route("nope"), None);
        assert_eq!(a.stt_route("remote>nope"), None);
        assert_eq!(
            a.stt_route("local>remote"),
            None,
            "앞이 원격, 뒤가 이 기기여야 한다"
        );
    }

    /// `>` 가 든 제공자 ID 는 이름 그대로 먼저 찾는다. 그래서 그런 ID 를 쓰는 `local` 경로는 그대로 돈다.
    #[test]
    fn a_provider_id_with_the_separator_is_found_by_its_exact_name_first() {
        let config = format!(
            "version: 1\nstt:\n  default: 'remote>local'\n{PROVIDERS}    'remote>local': {{ type: transcribe_cpp, model: qwen3-asr-1.7b }}\nllm:\n  chain: []\n"
        );
        let set = ConfigSet::from_sources(
            &Sources::new("/cfg")
                .with(FileKind::Config, config)
                .with(FileKind::Profiles, "version: 1\n")
                .with(FileKind::Dictionary, "version: 1\n"),
            Platform::MacOs,
        )
        .expect("local 경로는 겹침 검증에 걸리지 않는다")
        .value;
        let secrets = Secrets::new(Arc::new(MemorySecretStore::new()), |_| None);
        let a = Assembly::build(Arc::new(set), &secrets).unwrap();
        assert_eq!(a.stt_provider_name(None), "remote>local");
        assert_eq!(
            a.stt_route("remote>local"),
            Some(SttRoute::Local("remote>local".into()))
        );
    }

    /// 원격 키는 기기나 어느 프로필(꺼진 프로필 포함)이 원격 방식일 때만 읽는다.
    #[test]
    fn the_remote_key_is_read_only_when_some_route_uses_remote() {
        let (a, read) = build("  remote: remote\n", "  - id: plain\n");
        assert!(read.is_empty(), "{read:?}");
        assert!(a.key_problems().is_empty());

        let (a, read) = build(
            "  remote: remote\n",
            "  - id: off\n    enabled: false\n    stt: { mode: remote_only }\n",
        );
        assert_eq!(read, ["remote-stt"]);
        assert_eq!(
            a.key_problems(),
            [KeyProblem {
                provider: "remote".into(),
                error: SecretError::MissingKeychain {
                    name: "remote-stt".into()
                },
            }]
        );

        let (_, read) = build(
            "  mode: remote_first\n  remote: remote\n",
            "  - id: plain\n",
        );
        assert_eq!(read, ["remote-stt"]);
    }

    #[test]
    fn the_remote_provider_is_prebuilt_or_built_on_demand() {
        let (a, _) = build(
            "  mode: remote_first\n  remote: remote\n",
            "  - id: plain\n",
        );
        let remote = a.remote_stt("remote").unwrap();
        assert_eq!(remote.id(), "remote");
        assert!(!remote.capabilities().audio_leaves_device, "루프백");

        let (a, read) = build("  remote: remote\n", "  - id: plain\n");
        assert!(read.is_empty());
        assert_eq!(a.remote_stt("remote").unwrap().id(), "remote");
        assert!(matches!(
            a.remote_stt("local"),
            Err(AssemblyError::UnknownRemoteStt(name)) if name == "local"
        ));
    }

    #[test]
    fn stt_timeouts_default_by_provider_kind() {
        let (a, _) = build("  remote: remote\n", "  - id: plain\n");
        assert_eq!(a.stt_timeout("local"), DEFAULT_STT_TIMEOUT);
        assert_eq!(a.stt_timeout("remote"), DEFAULT_REMOTE_STT_TIMEOUT);
        assert_eq!(DEFAULT_REMOTE_STT_TIMEOUT, Duration::from_secs(10));
        assert_eq!(a.stt_timeout("nope"), DEFAULT_STT_TIMEOUT);
    }
}
