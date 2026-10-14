//! 카나리아(logging.md 「구현 규칙」 누출 시험): 키를 읽고 체인을 만들고 다시 읽는 동안 남긴 로그와
//! 디버그 출력 어디에도 키가 없다.
//!
//! 단위 시험과 다른 실행 파일로 둔다. tracing 은 로그 자리마다 「받는 구독자가 있는가」를 기억하는데,
//! 같은 프로세스의 다른 시험 스레드가 구독자 없이 먼저 지나가면 그 자리는 「안 받음」으로 남아 여기 구독자에도
//! 오지 않는다. 그러면 로그가 비어 누출 검사가 아무것도 안 보고 통과한다. 이 파일은 시험이 하나뿐이고
//! 구독자를 전역으로 건다.

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use secrecy::SecretString;
use talkloft_config::{FileKind, Platform};
use talkloft_engine::supervisor::SupervisorOptions;
use talkloft_runtime::secrets::{MemorySecretStore, SecretStore};
use talkloft_runtime::{Paths, Runtime, RuntimeOptions, Secrets};

const CANARY: &str = "sk-ant-CANARY-runtime-9b3e";

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn edit_config(root: &Path, edit: impl FnOnce(String) -> String) {
    let path = root.join("config").join(FileKind::Config.file_name());
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, edit(text)).unwrap();
}

#[test]
fn api_keys_never_reach_logs_or_debug_output() {
    let sink = Sink::default();
    let writer = sink.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();

    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(MemorySecretStore::new());
    store
        .set("anthropic", &SecretString::from(CANARY.to_owned()))
        .unwrap();
    let options = RuntimeOptions {
        paths: Paths::new(dir.path().join("config"), dir.path().join("data")),
        platform: Platform::MacOs,
        secrets: Secrets::new(Arc::clone(&store) as Arc<dyn SecretStore>, |name| {
            (name == "TALKLOFT_TEST_OPENAI").then(|| OsString::from(CANARY))
        }),
        resource_dir: None,
        engine: SupervisorOptions::default(),
    };

    let (runtime, report) = Runtime::start(options).unwrap();
    assert!(report.key_problems.is_empty());
    // env: 참조로 바꾼 제공자와, 키가 사라진 제공자도 함께 거친다.
    edit_config(dir.path(), |text| {
        text.replacen(
            "api_key: keychain:openai",
            "api_key: env:TALKLOFT_TEST_OPENAI",
            1,
        )
        .replacen(
            "chain: [anthropic-fast, local]",
            "chain: [anthropic-fast, openai-fast, local]",
            1,
        )
    });
    let outcome = runtime.reload();
    assert!(outcome.applied, "{:?}", outcome.diagnostics);
    store.delete("anthropic").unwrap();
    let outcome = runtime.reload();
    assert_eq!(outcome.key_problems.len(), 1);
    let assembly = runtime.assembly();
    let chain = assembly.profile_llm_chain(None).unwrap();
    let rendered = format!(
        "{assembly:?} {runtime:?} {:?} {outcome:?} {report:?} {:?}",
        runtime.secrets(),
        chain
            .entries()
            .iter()
            .map(|e| e.provider.id())
            .collect::<Vec<_>>(),
    );

    let logs = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
    // 로그가 실제로 모였는지부터 본다. 비어 있으면 아래 검사는 아무것도 보지 않은 것이다.
    assert!(
        logs.contains("anthropic-fast") && logs.contains("no API key"),
        "missing-key warning not logged: {logs}"
    );
    assert!(!logs.contains("CANARY"), "{logs}");
    assert!(!rendered.contains("CANARY"), "{rendered}");
}
