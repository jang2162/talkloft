//! 엔진 워커 격리 시험. 이 시험 실행 파일 자신이 워커다: `main` 첫 줄에서 `--transcribe-worker` 면
//! 워커로 돌고, 아니면 시험을 돈다(앱·CLI 의 `main` 과 같은 분기).
//!
//! 결함은 디버그 빌드의 주입 지점(`TALKLOFT_WORKER_FAULT`, supervisor/worker.rs)으로 만든다. 실제 GPU
//! 드라이버 충돌은 만들 수 없어서, 「GPU 백엔드를 올린 워커가 죽는다」를 주입으로 흉내 낸다.
//!
//! 모델이 필요한 시험은 아래 환경 변수가 있을 때만 돌고, 없으면 ignored 로 보고된다(CI 를 깨지 않음).
//!
//! ```text
//! TALKLOFT_TEST_MODEL=<gguf> TALKLOFT_TEST_WAV=<16 kHz mono 16-bit wav> \
//!   cargo test -p talkloft-engine --test supervisor -- --nocapture
//! ```

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use libtest_mimic::{Arguments, Failed, Trial};
use talkloft_engine::supervisor::{
    DeviceSelector, EngineError, EngineSupervisor, LoadSpec, SupervisorOptions,
};
use talkloft_engine::{EngineRequest, ModelSpec, TranscribeCppStt};
use transcribe_cpp::Backend;

fn main() {
    if talkloft_engine::is_worker_invocation() {
        std::process::exit(talkloft_engine::run_worker());
    }
    init_log_capture();
    let mut args = Arguments::from_args();
    // 시험마다 워커를 띄우고 죽이며, 죽일 워커를 「이 프로세스의 자식」으로 찾는다. 겹치면 남의 워커를 죽인다.
    args.test_threads = Some(1);
    let no_model = model_and_wav().is_none();
    let tests = vec![
        Trial::test(
            "worker_crash_during_load_is_an_error_not_a_crash_of_the_caller",
            worker_crash_during_load,
        ),
        Trial::test(
            "gpu_worker_crash_is_retried_in_a_cpu_only_worker",
            gpu_crash_retries_on_cpu_only_worker,
        ),
        Trial::test(
            "cpu_backend_never_starts_a_gpu_worker",
            cpu_backend_never_starts_a_gpu_worker,
        ),
        #[cfg(unix)]
        Trial::test(
            "killing_a_hung_worker_returns_promptly",
            killing_a_hung_worker_returns_promptly,
        ),
        Trial::test("model_transcribes_the_sample", model_transcribes_the_sample)
            .with_ignored_flag(no_model),
        Trial::test(
            "worker_dying_twice_mid_run_is_an_error",
            worker_dying_twice_mid_run_is_an_error,
        )
        .with_ignored_flag(no_model),
        Trial::test(
            "gpu_crash_mid_run_recovers_on_cpu",
            gpu_crash_mid_run_recovers_on_cpu,
        )
        .with_ignored_flag(no_model),
        Trial::test(
            "logs_never_carry_prompt_vocabulary_or_transcript",
            logs_carry_no_content,
        )
        .with_ignored_flag(no_model),
    ];
    libtest_mimic::run(&args, tests).exit();
}

// --- helpers ---------------------------------------------------------------

fn fault_env(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}

fn missing_model() -> PathBuf {
    std::env::temp_dir().join("talkloft-no-such-model.gguf")
}

fn auto_spec(path: PathBuf) -> LoadSpec {
    LoadSpec {
        path,
        backend: Backend::Auto,
        device: DeviceSelector::Auto,
    }
}

fn failed_message(result: Result<impl std::fmt::Debug, EngineError>) -> Result<String, Failed> {
    match result {
        Err(EngineError::Failed(message)) => Ok(message),
        other => Err(format!("expected EngineError::Failed, got {other:?}").into()),
    }
}

fn model_and_wav() -> Option<(PathBuf, PathBuf)> {
    let model = std::env::var_os("TALKLOFT_TEST_MODEL")?;
    let wav = std::env::var_os("TALKLOFT_TEST_WAV")?;
    Some((model.into(), wav.into()))
}

fn read_wav(path: &Path) -> Vec<f32> {
    let mut reader = hound::WavReader::open(path).expect("open wav");
    let spec = reader.spec();
    assert_eq!(
        (spec.sample_rate, spec.channels),
        (16_000, 1),
        "need 16 kHz mono"
    );
    reader
        .samples::<i16>()
        .map(|s| s.expect("wav sample") as f32 / 32768.0)
        .collect()
}

fn load_stt(worker_env: Vec<(OsString, OsString)>) -> Result<(TranscribeCppStt, Vec<f32>), Failed> {
    let (model, wav) = model_and_wav().ok_or("model not set")?;
    let engine = EngineSupervisor::with_options(SupervisorOptions {
        gpu_allowed: true,
        worker_env,
    });
    let stt = TranscribeCppStt::load(engine, ModelSpec::from_path("test-model", model))
        .map_err(|e| format!("load failed: {e}"))?;
    Ok((stt, read_wav(&wav)))
}

fn korean_request(pcm: &[f32]) -> EngineRequest {
    EngineRequest {
        pcm: Arc::from(pcm),
        language: Some("ko".into()),
        ..EngineRequest::default()
    }
}

/// Child processes of this test process (the workers).
#[cfg(unix)]
fn child_pids() -> Vec<i32> {
    let out = std::process::Command::new("pgrep")
        .arg("-P")
        .arg(std::process::id().to_string())
        .output()
        .expect("run pgrep");
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .filter_map(|pid| pid.parse().ok())
        .collect()
}

fn wait_for(what: &str, timeout: Duration, mut done: impl FnMut() -> bool) -> Result<(), Failed> {
    let started = Instant::now();
    while !done() {
        if started.elapsed() > timeout {
            return Err(format!("timed out waiting for {what}").into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

// Everything logged through tracing in this process, for the leak test.
static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();

struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn init_log_capture() {
    let logs = LOGS.get_or_init(Default::default).clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || Capture(logs.clone()))
        .init();
}

fn captured_logs() -> String {
    String::from_utf8_lossy(&LOGS.get().unwrap().lock().unwrap()).into_owned()
}

// --- tests without a model ------------------------------------------------

/// The worker aborts (as on a `GGML_ASSERT`) in every model load: the call
/// comes back as an error in this process, which keeps running.
fn worker_crash_during_load() -> Result<(), Failed> {
    let engine = EngineSupervisor::with_options(SupervisorOptions {
        gpu_allowed: true,
        worker_env: fault_env(&[("TALKLOFT_WORKER_FAULT", "abort@load")]),
    });
    let message = failed_message(engine.load(auto_spec(missing_model())))?;
    if !message.contains("crashed") {
        return Err(format!("expected a worker crash, got: {message}").into());
    }
    if engine.loaded().is_some() {
        return Err("a model reads as loaded after the crash".into());
    }
    // The supervisor itself still works: the next load starts a fresh worker.
    let message = failed_message(engine.load(LoadSpec {
        backend: Backend::Cpu,
        ..auto_spec(missing_model())
    }))?;
    if !message.contains("crashed") {
        return Err(format!("expected the fault again, got: {message}").into());
    }
    Ok(())
}

/// A worker with GPU backends dies while registering them (a broken
/// driver). The supervisor marks the GPU unavailable and loads in a CPU-only
/// worker, which the fault does not reach: the error is then the CPU
/// worker's ordinary "failed to load model", not a crash.
fn gpu_crash_retries_on_cpu_only_worker() -> Result<(), Failed> {
    let engine = EngineSupervisor::with_options(SupervisorOptions {
        gpu_allowed: true,
        worker_env: fault_env(&[
            ("TALKLOFT_WORKER_FAULT", "abort@init"),
            ("TALKLOFT_WORKER_FAULT_GPU_ONLY", "1"),
        ]),
    });
    let message = failed_message(engine.load(auto_spec(missing_model())))?;
    if !message.contains("Failed to load model") {
        return Err(format!("expected the CPU-only worker's load error, got: {message}").into());
    }
    // While the GPU is marked unavailable no worker lists devices.
    if engine.devices().is_some() {
        return Err("devices were listed, so the GPU was not marked unavailable".into());
    }
    Ok(())
}

/// With the CPU backend the model worker is CPU-only from the start: a
/// GPU-only init fault never fires and the GPU is not blamed.
fn cpu_backend_never_starts_a_gpu_worker() -> Result<(), Failed> {
    let engine = EngineSupervisor::with_options(SupervisorOptions {
        gpu_allowed: true,
        worker_env: fault_env(&[
            ("TALKLOFT_WORKER_FAULT", "abort@init"),
            ("TALKLOFT_WORKER_FAULT_GPU_ONLY", "1"),
        ]),
    });
    let message = failed_message(engine.load(LoadSpec {
        backend: Backend::Cpu,
        ..auto_spec(missing_model())
    }))?;
    if !message.contains("Failed to load model") {
        return Err(format!("unexpected error: {message}").into());
    }
    Ok(())
}

/// A worker hung in a load is killed from outside (as the OS or a user
/// might). The caller gets an error back at once, not at the 180 s load
/// deadline, and the retry runs in a fresh CPU-only worker.
#[cfg(unix)]
fn killing_a_hung_worker_returns_promptly() -> Result<(), Failed> {
    let marker_dir = tempfile::tempdir()?;
    let marker = marker_dir.path().join("fired");
    let engine = EngineSupervisor::with_options(SupervisorOptions {
        gpu_allowed: true,
        worker_env: vec![
            ("TALKLOFT_WORKER_FAULT".into(), "hang@load".into()),
            ("TALKLOFT_WORKER_FAULT_ONCE".into(), marker.clone().into()),
        ],
    });
    let load = {
        let engine = engine.clone();
        thread::spawn(move || engine.load(auto_spec(missing_model())))
    };
    wait_for("the worker to hang", Duration::from_secs(60), || {
        marker.exists()
    })?;
    let pids = child_pids();
    if pids.len() != 1 {
        return Err(format!("expected one worker, found {pids:?}").into());
    }
    let killed = Instant::now();
    // SAFETY: sending a signal to our own child process.
    unsafe { libc::kill(pids[0], libc::SIGKILL) };
    let result = load.join().map_err(|_| "load thread panicked")?;
    let took = killed.elapsed();
    let message = failed_message(result)?;
    println!("hung worker killed; load returned in {took:?}: {message}");
    if took > Duration::from_secs(30) {
        return Err(format!("load returned only after {took:?}").into());
    }
    // The fault fired once; the CPU-only retry reached the real load.
    if !message.contains("Failed to load model") {
        return Err(format!("expected the retry's load error, got: {message}").into());
    }
    Ok(())
}

// --- tests with a model ----------------------------------------------------

fn model_transcribes_the_sample() -> Result<(), Failed> {
    let (stt, pcm) = load_stt(Vec::new())?;
    let provenance = stt.provenance();
    let started = Instant::now();
    let result = stt.transcribe(korean_request(&pcm))?;
    println!(
        "device={} backend={} audio={:.2}s took={:?} engine_elapsed={:?}\ntext: {}",
        provenance.device,
        provenance.backend,
        pcm.len() as f64 / 16_000.0,
        started.elapsed(),
        result.elapsed,
        result.text
    );
    if result.text.trim().is_empty() {
        return Err("empty transcript".into());
    }
    Ok(())
}

/// Every worker aborts in the run: the crash is retried once in a fresh
/// worker, which aborts too, so the caller gets an error.
fn worker_dying_twice_mid_run_is_an_error() -> Result<(), Failed> {
    // Fault only at `run`; the warm-up run in `load` would hit it too, so
    // load first without the fault.
    let (model, wav) = model_and_wav().ok_or("model not set")?;
    let engine = EngineSupervisor::with_options(SupervisorOptions {
        gpu_allowed: true,
        worker_env: fault_env(&[("TALKLOFT_WORKER_FAULT", "abort@run")]),
    });
    engine.load(auto_spec(model))?;
    let message = failed_message(engine.transcribe(read_wav(&wav), Default::default()))?;
    println!("run after two crashes: {message}");
    if !message.contains("crashed") {
        return Err(format!("expected a crash, got: {message}").into());
    }
    Ok(())
}

/// A crash that only happens on the GPU: the run is retried on CPU and
/// succeeds, and the model now reads as running on the CPU.
fn gpu_crash_mid_run_recovers_on_cpu() -> Result<(), Failed> {
    let (model, wav) = model_and_wav().ok_or("model not set")?;
    let engine = EngineSupervisor::with_options(SupervisorOptions {
        gpu_allowed: true,
        worker_env: fault_env(&[
            ("TALKLOFT_WORKER_FAULT", "abort@run"),
            ("TALKLOFT_WORKER_FAULT_GPU_ONLY", "1"),
        ]),
    });
    let info = engine.load(auto_spec(model))?;
    if !info.on_gpu {
        println!(
            "model loaded on {} (no GPU): nothing to recover from",
            info.backend
        );
        return Ok(());
    }
    let transcript = engine.transcribe(read_wav(&wav), Default::default())?;
    let now = engine.loaded().ok_or("model no longer loaded")?;
    println!(
        "recovered on {} after a GPU crash: {}",
        now.backend, transcript.text
    );
    if now.on_gpu {
        return Err("still on the GPU after the GPU crash".into());
    }
    Ok(())
}

/// D-24: with the worker logging at `trace`, nothing logged in this process
/// holds the prompt, the vocabulary or the transcript.
fn logs_carry_no_content() -> Result<(), Failed> {
    const PROMPT_CANARY: &str = "카나리아프롬프트qz71";
    const VOCAB_CANARY: &str = "canaryvocabqz72";
    let (stt, pcm) = load_stt(fault_env(&[("TALKLOFT_TRANSCRIBE_WORKER_LOG", "trace")]))?;
    let before = captured_logs().len();
    let result = stt.transcribe(EngineRequest {
        vocabulary: vec![VOCAB_CANARY.into()],
        context_prompt: Some(PROMPT_CANARY.into()),
        ..korean_request(&pcm)
    })?;
    // Let the stderr reader forward the worker's last lines.
    thread::sleep(Duration::from_millis(300));
    let logs = captured_logs();
    let new_lines = &logs[before..];
    println!("{} bytes of log during the run", new_lines.len());
    if std::env::var_os("TALKLOFT_TEST_SHOW_LOGS").is_some() {
        println!("{new_lines}");
    }
    for canary in [PROMPT_CANARY, VOCAB_CANARY, result.text.trim()] {
        if !canary.is_empty() && logs.contains(canary) {
            return Err(format!("log holds content ({} chars)", canary.chars().count()).into());
        }
    }
    if new_lines.is_empty() {
        return Err("nothing was logged at trace level: the check proves nothing".into());
    }
    Ok(())
}
