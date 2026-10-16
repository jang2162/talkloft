//! 조립 시험: 임시 설정·데이터 폴더와 가짜 키 저장소로 실제 타입의 구성을 만든다. 모델·네트워크·키체인을
//! 쓰지 않는다.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use secrecy::SecretString;
use talkloft_config::{FileKind, Platform};
use talkloft_engine::supervisor::SupervisorOptions;

use crate::secrets::{MemorySecretStore, SecretError, SecretStore};
use crate::*;

const CANARY: &str = "sk-ant-CANARY-runtime-9b3e";

fn options(root: &Path, store: Arc<MemorySecretStore>) -> RuntimeOptions {
    RuntimeOptions {
        paths: Paths::new(root.join("config"), root.join("data")),
        platform: Platform::MacOs,
        secrets: Secrets::new(store, |name| {
            (name == "TALKLOFT_TEST_OPENAI").then(|| OsString::from(CANARY))
        }),
        resource_dir: None,
        engine: SupervisorOptions::default(),
    }
}

fn edit_config(root: &Path, edit: impl FnOnce(String) -> String) {
    let path = root.join("config").join(FileKind::Config.file_name());
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, edit(text)).unwrap();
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

    assert_eq!(report.created_files.len(), 3);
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
    let config_path = dir.path().join("config").join(FileKind::Config.file_name());
    let before = fs::read(&config_path).unwrap();

    let (second, report) = Runtime::start(options(dir.path(), store)).unwrap();

    assert!(report.created_files.is_empty());
    assert_eq!(second.device_id(), first_id);
    assert_eq!(fs::read(&config_path).unwrap(), before);
}

#[test]
fn invalid_config_at_start_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    edit_config(dir.path(), |text| {
        text.replacen("default: local ", "default: missing ", 1)
    });

    let result = Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new())));

    assert!(matches!(result, Err(RuntimeError::Config(_))), "{result:?}");
}

#[test]
fn default_chain_uses_provider_and_global_timeouts_and_budget() {
    let dir = tempfile::tempdir().unwrap();
    Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    // 전역 기본값과 제공자별 값이 달라야 어느 쪽을 썼는지 가려진다.
    edit_config(dir.path(), |text| {
        text.replacen(
            "timeout_ms: 2000                    #",
            "timeout_ms: 1500 #",
            1,
        )
        .replacen("budget_ms: 3500", "budget_ms: 3200", 1)
    });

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
    assert_eq!(settings.vocabulary, config.dictionary.vocabulary);
    assert!(!settings.vocabulary.is_empty());
}

#[test]
fn vocabulary_is_dropped_when_use_vocabulary_is_off() {
    let dir = tempfile::tempdir().unwrap();
    Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    edit_config(dir.path(), |text| {
        text.replacen("use_vocabulary: true", "use_vocabulary: false", 1)
    });

    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();

    assert!(runtime.assembly().stt_settings(None).vocabulary.is_empty());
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
    Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    let profiles = dir
        .path()
        .join("config")
        .join(FileKind::Profiles.file_name());
    let text = fs::read_to_string(&profiles).unwrap();
    assert_eq!(text.matches("llm: { style: casual }").count(), 1);
    fs::write(
        &profiles,
        text.replacen(
            "llm: { style: casual }",
            "llm: { style: casual, command_chain: [openai-fast] }",
            1,
        ),
    )
    .unwrap();

    let (runtime, report) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();

    assert!(runtime.assembly().llm_provider("openai-fast").is_some());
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

    let good = runtime.assembly();
    edit_config(dir.path(), |text| {
        text.replacen("chain: [anthropic-fast, local]", "chain: [ghost]", 1)
    });
    let outcome = runtime.reload();
    assert!(!outcome.applied);
    assert!(outcome.diagnostics.has_errors());
    assert!(Arc::ptr_eq(&good, &runtime.assembly()));
}

#[test]
fn stt_for_a_model_that_is_not_downloaded_fails_clearly() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();

    let error = runtime.load_stt("local").unwrap_err();

    assert!(
        matches!(&error, stt::SttError::NotDownloaded { model, .. } if model == "whisper-large-v3-turbo"),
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
    // 기본 파일의 값에 기대지 않고 Silero 를 명시한다. 마이크를 열지 않는 것은 audio 가 장치보다 모델을 먼저
    // 확인하기 때문이다.
    talkloft_config::create_default_files(&options.paths.config_dir, Platform::MacOs).unwrap();
    edit_config(dir.path(), |text| {
        let mut in_vad = false;
        text.lines()
            .map(|line| {
                if !line.starts_with(' ') {
                    in_vad = line.starts_with("vad:");
                }
                if in_vad && line.trim_start().starts_with("backend:") {
                    "  backend: silero".to_owned()
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    });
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
        })
    }
}

fn stt_timeout_config(root: &Path, local_ms: u32) {
    edit_config(root, |text| {
        text.replacen(
            "      device: auto                    # auto | gpu | cpu\n",
            &format!("      device: auto                    # auto | gpu | cpu\n      timeout_ms: {local_ms}\n"),
            1,
        )
    });
}

#[test]
fn stt_timeout_is_the_provider_setting_or_a_finite_default() {
    let dir = tempfile::tempdir().unwrap();
    Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    stt_timeout_config(dir.path(), 45_000);

    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    let assembly = runtime.assembly();

    assert_eq!(assembly.stt_timeout("local"), Duration::from_millis(45_000));
    // 값이 없는 제공자와 설정에 없는 이름(평가 도구가 따로 올린 것 등)은 runtime 기본값이다. 끝이 있어야 한다.
    assert_eq!(assembly.stt_timeout("local-qwen"), DEFAULT_STT_TIMEOUT);
    assert_eq!(assembly.stt_timeout("nope"), DEFAULT_STT_TIMEOUT);
    assert_eq!(DEFAULT_STT_TIMEOUT, Duration::from_secs(60));
}

/// 멈춘 STT 는 설정한 시간 뒤 시간 초과로 끝나고, 체인은 다음 칸으로 넘어간다.
#[tokio::test]
async fn stuck_stt_times_out_after_the_configured_time_and_the_chain_moves_on() {
    let dir = tempfile::tempdir().unwrap();
    Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    stt_timeout_config(dir.path(), 50);
    let (runtime, _) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();
    let chain = runtime.assembly().stt_chain([
        Arc::new(NamedStt {
            id: "local",
            hang: true,
        }) as Arc<dyn talkloft_core::SttProvider>,
        Arc::new(NamedStt {
            id: "local-qwen",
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
        talkloft_core::SttOutput::Provider { provider, .. } => assert_eq!(provider, "local-qwen"),
        other => panic!("expected the next provider's result, got {other:?}"),
    }
    assert_eq!(out.attempts[0].provider, "local");
    assert_eq!(out.attempts[0].outcome.as_str(), "timeout");
    assert!(started.elapsed() >= Duration::from_millis(50));
}
