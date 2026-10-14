//! 받아 둔 실제 모델로 runtime 이 STT 제공자를 끝까지 올리는지 본다. 이 시험 실행 파일 자신이 엔진
//! 워커다: `main` 첫 줄에서 `--transcribe-worker` 면 워커로 돈다(앱·CLI 의 `main` 과 같은 분기).
//!
//! 모델이 있는 데이터 폴더를 줄 때만 돌고, 없으면 ignored 로 보고된다(CI 를 깨지 않음). 데이터 폴더는
//! 읽기만 한다 — 시험은 임시 폴더에 설정·DB 를 만들고 `models/` 만 링크로 가리킨다.
//!
//! ```text
//! TALKLOFT_E2E_DATA_DIR="$HOME/Library/Application Support/talkloft/data" \
//!   cargo test -p talkloft-runtime --test real_model -- --nocapture
//! ```
//! 모델은 `TALKLOFT_E2E_MODEL`(기본 `whisper-small`)이고 `talkloft models download` 로 받아 둔다.

use std::path::PathBuf;
use std::sync::Arc;

use libtest_mimic::{Arguments, Failed, Trial};
use talkloft_config::{FileKind, Platform};
use talkloft_core::SttRequest;
use talkloft_engine::supervisor::SupervisorOptions;
use talkloft_runtime::secrets::MemorySecretStore;
use talkloft_runtime::{Paths, Runtime, RuntimeOptions, Secrets};

fn main() {
    if talkloft_engine::is_worker_invocation() {
        std::process::exit(talkloft_engine::run_worker());
    }
    let args = Arguments::from_args();
    let tests = vec![
        Trial::test(
            "default_stt_provider_loads_and_transcribes",
            loads_and_transcribes,
        )
        .with_ignored_flag(data_dir().is_none()),
    ];
    libtest_mimic::run(&args, tests).exit();
}

fn data_dir() -> Option<PathBuf> {
    std::env::var_os("TALKLOFT_E2E_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn loads_and_transcribes() -> Result<(), Failed> {
    let source = data_dir().ok_or("set TALKLOFT_E2E_DATA_DIR")?;
    let model = std::env::var("TALKLOFT_E2E_MODEL").unwrap_or_else(|_| "whisper-small".into());
    let dir = tempfile::tempdir()?;
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data)?;
    link_dir(&source.join("models"), &data.join("models"))?;

    let paths = Paths::new(dir.path().join("config"), &data);
    let options = |paths: Paths| RuntimeOptions {
        paths,
        platform: Platform::current(),
        secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None),
        resource_dir: None,
        engine: SupervisorOptions {
            gpu_allowed: true,
            ..SupervisorOptions::default()
        },
    };
    // 첫 실행으로 기본 파일을 만들고, 기본 제공자 `local` 의 모델만 받아 둔 것으로 바꾼다.
    drop(Runtime::start(options(paths.clone()))?);
    let config_path = paths.config_dir.join(FileKind::Config.file_name());
    let text = std::fs::read_to_string(&config_path)?;
    std::fs::write(
        &config_path,
        text.replacen(
            "model: whisper-large-v3-turbo",
            &format!("model: {model}"),
            1,
        ),
    )?;
    let (runtime, _) = Runtime::start(options(paths))?;

    let name = runtime.assembly().stt_provider_name(None).to_owned();
    let stt = runtime.load_stt(&name)?;
    let provenance = stt.provenance();
    if !provenance.verified {
        return Err(format!("{model} loaded without a verification record").into());
    }
    let settings = runtime.assembly().stt_settings(None);
    let result = stt.transcribe_blocking(&SttRequest {
        pcm: Arc::from(vec![0.0_f32; 16_000]),
        language: settings.language,
        vocabulary: settings.vocabulary,
        context_prompt: None,
    })?;
    println!(
        "provider {name}: model {} on {} ({} ms)",
        result.model,
        provenance.backend,
        result.elapsed.as_millis()
    );
    Ok(())
}

#[cfg(unix)]
fn link_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}

// Windows 의 심볼릭 링크는 개발자 모드나 관리자 권한이 있어야 만들어진다. 없으면 시험이 그 오류로 실패한다.
#[cfg(windows)]
fn link_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(from, to)
}
