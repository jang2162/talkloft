//! 데스크톱 몫(엔진·모델·VAD 자원)을 얹은 [`Runtime`] 시험. 설정 DB·쓰기 경로·구성 시험은 `talkloft-host` 에 있다
//! (D-72). 모델·네트워크·키체인을 쓰지 않는다.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use talkloft_config::settings::Change;
use talkloft_config::{KeyPath, Platform};
use talkloft_engine::supervisor::SupervisorOptions;

use crate::secrets::MemorySecretStore;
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
    let (runtime, _) = Runtime::start(options(root, Arc::new(MemorySecretStore::new()))).unwrap();
    runtime
        .write_settings(Edit::Import(set_key(path, value)))
        .unwrap();
}

/// runtime 은 host 를 이 머신의 호스트 이름으로 열고, 같은 데이터 폴더를 함께 쓴다.
#[test]
fn start_opens_the_host_in_the_data_folder_under_this_machines_name() {
    let dir = tempfile::tempdir().unwrap();

    let (runtime, report) =
        Runtime::start(options(dir.path(), Arc::new(MemorySecretStore::new()))).unwrap();

    assert!(report.settings_created);
    assert_eq!(runtime.host().data_dir(), runtime.paths().data_dir);
    assert_eq!(runtime.device_id(), runtime.host().device_id());
    let store = runtime.store().lock().unwrap();
    let row = store.get_device(&runtime.device_id()).unwrap().unwrap();
    assert_eq!(row.name, device::host_name());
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
