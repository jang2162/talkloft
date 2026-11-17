//! 엔진 워커 격리와 `SttProvider` 구현 시험. 이 시험 실행 파일 자신이 워커다: `main` 첫 줄에서
//! `--transcribe-worker` 면 워커로 돌고, 아니면 시험을 돈다(앱·CLI 의 `main` 과 같은 분기).
//!
//! 결함은 디버그 빌드의 주입 지점(`TALKLOFT_WORKER_FAULT`, supervisor/worker.rs 의 `inject_fault`)으로
//! 만든다. 실제 GPU 드라이버 충돌은 만들 수 없어서 「GPU 백엔드를 올린 워커가 죽는다」를 주입으로 흉내 낸다.
//!
//! 모델이 필요한 시험은 아래 환경 변수가 있을 때만 돌고, 없으면 ignored 로 보고된다(CI 를 깨지 않음).
//! 모델은 Whisper·Qwen3-ASR 어느 gguf 든 된다.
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
use talkloft_core::{
    CancelToken, ChainEntry, FallbackReason, ProviderError, Sensitive, SttChain, SttOutput,
    SttProvider, SttRequest,
};
use talkloft_engine::catalog::Catalog;
use talkloft_engine::models::ModelStore;
use talkloft_engine::supervisor::{
    DeviceSelector, EngineError, EngineSupervisor, LoadSpec, SupervisorOptions,
};
use talkloft_engine::{ModelSpec, TranscribeCppStt};
use transcribe_cpp::Backend;

fn main() {
    if talkloft_engine::is_worker_invocation() {
        std::process::exit(talkloft_engine::run_worker());
    }
    init_log_capture();
    // 규칙 4: 개발자 셸에 덤프 변수가 남아 있어도 워커는 오디오 파생 텐서를 쓰지 않아야 한다. 모든 워커가
    // 이 환경을 물려받는다. `no_tensor_dump_reaches_the_disk` 가 이 폴더가 비어 있는지 본다.
    std::env::set_var("TRANSCRIBE_DUMP_DIR", dump_dir());
    let mut args = Arguments::from_args();
    // 시험마다 워커를 띄우고 죽이며, 죽일 워커를 「이 프로세스의 자식」으로 찾는다. 겹치면 남의 워커를 죽인다.
    args.test_threads = Some(1);
    let no_model = model_and_wav().is_none();
    let with_model = |name: &str, run: fn() -> Result<(), Failed>| {
        Trial::test(name, run).with_ignored_flag(no_model)
    };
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
        with_model("model_transcribes_the_sample", model_transcribes_the_sample),
        with_model(
            "worker_dying_twice_mid_run_is_an_error",
            worker_dying_twice_mid_run_is_an_error,
        ),
        with_model(
            "gpu_crash_mid_run_recovers_on_cpu",
            gpu_crash_mid_run_recovers_on_cpu,
        ),
        with_model(
            "logs_never_carry_prompt_vocabulary_or_transcript",
            logs_carry_no_content,
        ),
        with_model(
            "stt_provider_transcribes_through_the_trait",
            stt_provider_transcribes,
        ),
        with_model(
            "stt_provider_cancel_kills_a_hung_run_and_recovers",
            stt_provider_cancel,
        ),
        with_model(
            "result_names_the_device_that_ran_it",
            result_names_the_device_that_ran_it,
        ),
        with_model(
            "chain_timeout_stops_the_hung_worker",
            chain_timeout_stops_the_hung_worker,
        ),
        #[cfg(unix)]
        with_model(
            "chain_success_keeps_the_worker",
            chain_success_keeps_the_worker,
        ),
        with_model(
            "stt_result_carries_the_verified_catalog_file",
            stt_result_carries_the_verified_catalog_file,
        ),
        with_model(
            "no_tensor_dump_reaches_the_disk",
            no_tensor_dump_reaches_the_disk,
        ),
    ];
    libtest_mimic::run(&args, tests).exit();
}

// --- 도움 함수 ---------------------------------------------------------------

fn fault_env(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}

fn dump_dir() -> PathBuf {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("dump dir"))
        .path()
        .to_path_buf()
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

fn korean_request(pcm: &[f32]) -> SttRequest {
    SttRequest {
        pcm: Arc::from(pcm),
        language: Some("ko".into()),
        vocabulary: Vec::new(),
        context_terms: 0,
        context_prompt: None,
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
}

/// 이 시험 프로세스의 자식 프로세스(워커들).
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

// 누출 시험용: 이 프로세스가 tracing 으로 남긴 모든 것.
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

// --- 모델 없이 도는 시험 -------------------------------------------------------

/// 워커가 모델을 올릴 때마다 죽는다(`GGML_ASSERT` 의 abort 처럼). 호출은 이 프로세스에 오류로 돌아오고,
/// 이 프로세스는 계속 돈다.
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
    // 감독자는 그대로 쓸 수 있다: 다음 올리기는 새 워커를 띄운다.
    let message = failed_message(engine.load(LoadSpec {
        backend: Backend::Cpu,
        ..auto_spec(missing_model())
    }))?;
    if !message.contains("crashed") {
        return Err(format!("expected the fault again, got: {message}").into());
    }
    Ok(())
}

/// GPU 백엔드를 올린 워커가 백엔드 등록 중에 죽는다(망가진 드라이버). 감독자는 GPU 를 못 쓰는 것으로
/// 표시하고 CPU 전용 워커에서 다시 올린다. 그 워커에는 결함이 닿지 않으므로, 오류는 충돌이 아니라
/// CPU 워커의 평범한 「모델을 올리지 못함」이다.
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
    // GPU 를 못 쓰는 것으로 표시된 동안에는 어떤 워커도 장치 목록을 만들지 않는다.
    if engine.devices().is_some() {
        return Err("devices were listed, so the GPU was not marked unavailable".into());
    }
    Ok(())
}

/// CPU 백엔드를 고르면 모델 워커가 처음부터 CPU 전용이다: GPU 전용 결함이 일어나지 않고 GPU 탓도 하지 않는다.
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

/// 모델을 올리다 멈춘 워커를 밖에서 죽인다(OS 나 사용자가 그러듯이). 호출은 올리기 기한(180초)이 아니라
/// 곧바로 오류로 돌아오고, 다시 시도는 새 CPU 전용 워커에서 한다.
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
    // SAFETY: 이 프로세스의 자식에게 신호를 보낸다.
    unsafe { libc::kill(pids[0], libc::SIGKILL) };
    let result = load.join().map_err(|_| "load thread panicked")?;
    let took = killed.elapsed();
    let message = failed_message(result)?;
    println!("hung worker killed; load returned in {took:?}: {message}");
    if took > Duration::from_secs(30) {
        return Err(format!("load returned only after {took:?}").into());
    }
    // 결함은 한 번만 일어났다. CPU 전용 다시 시도는 실제 올리기까지 갔다.
    if !message.contains("Failed to load model") {
        return Err(format!("expected the retry's load error, got: {message}").into());
    }
    Ok(())
}

// --- 모델이 있어야 도는 시험 ---------------------------------------------------

fn model_transcribes_the_sample() -> Result<(), Failed> {
    let (stt, pcm) = load_stt(Vec::new())?;
    let provenance = stt.provenance();
    let started = Instant::now();
    let result = stt.transcribe_blocking(&korean_request(&pcm))?;
    println!(
        "device={} backend={} audio={:.2}s took={:?} engine_elapsed={:?}\ntext: {}",
        provenance.device,
        provenance.backend,
        pcm.len() as f64 / 16_000.0,
        started.elapsed(),
        result.elapsed,
        result.text.expose()
    );
    if result.text.is_empty() {
        return Err("empty transcript".into());
    }
    Ok(())
}

/// 모든 워커가 실행 중에 죽는다: 충돌은 새 워커에서 한 번 다시 시도되고, 그 워커도 죽으므로 호출은 오류다.
fn worker_dying_twice_mid_run_is_an_error() -> Result<(), Failed> {
    // 결함은 `run` 에만 건다. `TranscribeCppStt::load` 의 준비 운전도 run 이라 감독자로 직접 올린다.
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

/// GPU 에서만 일어나는 충돌: 실행은 CPU 에서 다시 시도돼 성공하고, 모델은 이제 CPU 에 있다고 읽힌다.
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

/// D-24: 워커가 `trace` 수준으로 로그를 남겨도, 이 프로세스의 로그 어디에도 프롬프트·용어·전사 텍스트가 없다.
fn logs_carry_no_content() -> Result<(), Failed> {
    const PROMPT_CANARY: &str = "카나리아프롬프트qz71";
    const VOCAB_CANARY: &str = "canaryvocabqz72";
    let (stt, pcm) = load_stt(fault_env(&[("TALKLOFT_TRANSCRIBE_WORKER_LOG", "trace")]))?;
    let before = captured_logs().len();
    let result = stt.transcribe_blocking(&SttRequest {
        vocabulary: vec![VOCAB_CANARY.into()],
        context_terms: 0,
        context_prompt: Some(Sensitive::from(PROMPT_CANARY)),
        ..korean_request(&pcm)
    })?;
    // 표준 오류를 읽는 스레드가 워커의 마지막 줄을 넘길 시간을 준다.
    thread::sleep(Duration::from_millis(300));
    let logs = captured_logs();
    let new_lines = &logs[before..];
    println!("{} bytes of log during the run", new_lines.len());
    if std::env::var_os("TALKLOFT_TEST_SHOW_LOGS").is_some() {
        println!("{new_lines}");
    }
    for canary in [PROMPT_CANARY, VOCAB_CANARY, result.text.expose().as_str()] {
        if !canary.is_empty() && logs.contains(canary) {
            return Err(format!("log holds content ({} chars)", canary.chars().count()).into());
        }
    }
    if new_lines.is_empty() {
        return Err("nothing was logged at trace level: the check proves nothing".into());
    }
    Ok(())
}

/// core 의 `SttProvider` 로 부른다: 설정 이름, 올린 모델의 기능, 결과의 모델 ID 가 맞는다.
fn stt_provider_transcribes() -> Result<(), Failed> {
    let (stt, pcm) = load_stt(Vec::new())?;
    let arch = stt.engine().loaded().ok_or("model not loaded")?.arch;
    let provider: Arc<dyn SttProvider> = Arc::new(stt.with_id("local"));
    let caps = provider.capabilities();
    println!("capabilities: {caps:?}");
    // Whisper 에는 용어 목록을 넘기지 않는다(D-39). 다른 계열(Qwen3-ASR)은 받는다. 문맥 프롬프트는 둘 다 넘긴다.
    let vocabulary = !arch.eq_ignore_ascii_case("whisper");
    if caps.audio_leaves_device || caps.vocabulary != vocabulary || !caps.context_prompt {
        return Err(format!("unexpected capabilities for {arch}: {caps:?}").into());
    }
    let result =
        runtime().block_on(provider.transcribe(korean_request(&pcm), CancelToken::new()))?;
    println!(
        "{} via {}: {}",
        result.model,
        provider.id(),
        result.text.expose()
    );
    if provider.id() != "local" || result.model != "test-model" || result.text.is_empty() {
        return Err(format!("unexpected result {result:?}").into());
    }
    // 이미 취소된 토큰이면 엔진에 보내지 않는다.
    let cancelled = CancelToken::new();
    cancelled.cancel();
    let early = runtime().block_on(provider.transcribe(korean_request(&pcm), cancelled));
    if !matches!(early, Err(ProviderError::Cancelled)) {
        return Err(format!("expected Cancelled, got {early:?}").into());
    }
    Ok(())
}

/// 실행 중에 멈춘 워커: 취소 토큰이 울리면 곧바로 `Cancelled` 가 돌아오고, 다음 전사는 새 워커에서 된다.
fn stt_provider_cancel() -> Result<(), Failed> {
    let marker_dir = tempfile::tempdir()?;
    let marker = marker_dir.path().join("fired");
    // 표식 파일이 있으면 결함이 일어나지 않는다. 올리기의 준비 운전 동안 만들어 두고, 올린 뒤 지운다.
    std::fs::write(&marker, b"")?;
    let (stt, pcm) = load_stt(vec![
        ("TALKLOFT_WORKER_FAULT".into(), "hang@run".into()),
        ("TALKLOFT_WORKER_FAULT_ONCE".into(), marker.clone().into()),
    ])?;
    std::fs::remove_file(&marker)?;

    let cancel = CancelToken::new();
    // current-thread 런타임은 block_on 안에서만 돈다. 기다리는 동안 전사가 진행되게 따로 스레드에서 돌린다.
    let run = {
        let (stt, cancel, req) = (stt.clone(), cancel.clone(), korean_request(&pcm));
        thread::spawn(move || runtime().block_on(SttProvider::transcribe(&stt, req, cancel)))
    };
    wait_for("the worker to hang", Duration::from_secs(60), || {
        marker.exists()
    })?;
    let cancelled_at = Instant::now();
    cancel.cancel();
    let result = run.join().map_err(|_| "transcribe thread panicked")?;
    let took = cancelled_at.elapsed();
    println!("cancel returned {result:?} in {took:?}");
    if !matches!(result, Err(ProviderError::Cancelled)) || took > Duration::from_secs(2) {
        return Err(format!("expected a prompt Cancelled, got {result:?} after {took:?}").into());
    }
    // 워커를 죽이지 않았다면 다음 전사는 멈춘 실행 뒤에 줄 서서 GPU 기한(60초)까지 기다린다.
    let rt = runtime();
    let next_started = Instant::now();
    let next = rt.block_on(SttProvider::transcribe(
        &stt,
        korean_request(&pcm),
        CancelToken::new(),
    ))?;
    if next.text.is_empty() {
        return Err("empty transcript after the cancel".into());
    }
    let next_took = next_started.elapsed();
    println!("next transcription (fresh worker + reload) took {next_took:?}");
    if next_took > Duration::from_secs(20) {
        return Err(format!(
            "next transcription waited {next_took:?}: the hung worker was not killed"
        )
        .into());
    }
    Ok(())
}

/// 결과의 기록용 정보는 실제로 처리한 장치를 말한다: GPU 에서 죽고 CPU 에서 다시 한 전사는 `"cpu"`.
fn result_names_the_device_that_ran_it() -> Result<(), Failed> {
    let marker_dir = tempfile::tempdir()?;
    let marker = marker_dir.path().join("fired");
    std::fs::write(&marker, b"")?;
    let (stt, pcm) = load_stt(vec![
        ("TALKLOFT_WORKER_FAULT".into(), "abort@run".into()),
        ("TALKLOFT_WORKER_FAULT_GPU_ONLY".into(), "1".into()),
        ("TALKLOFT_WORKER_FAULT_ONCE".into(), marker.clone().into()),
    ])?;
    let before = stt.provenance();
    if before.device != "gpu" {
        println!(
            "model loaded on {} (no GPU): nothing to check",
            before.backend
        );
        return Ok(());
    }
    std::fs::remove_file(&marker)?;
    let result = stt.transcribe_blocking(&korean_request(&pcm))?;
    println!("before={before:?}\nafter={:?}", result.provenance);
    if result.provenance.device != "cpu" {
        return Err(format!(
            "expected cpu after the GPU crash, got {:?}",
            result.provenance
        )
        .into());
    }
    Ok(())
}

/// `hang@run` 결함을 올리기가 끝난 뒤에만 일으키는 워커 환경. 표식 파일이 있으면 결함이 일어나지 않으므로
/// 올리기의 준비 운전 동안 만들어 두고 올린 뒤 지운다.
fn hang_after_load() -> Result<(TranscribeCppStt, Vec<f32>, PathBuf, tempfile::TempDir), Failed> {
    let marker_dir = tempfile::tempdir()?;
    let marker = marker_dir.path().join("fired");
    std::fs::write(&marker, b"")?;
    let (stt, pcm) = load_stt(vec![
        ("TALKLOFT_WORKER_FAULT".into(), "hang@run".into()),
        ("TALKLOFT_WORKER_FAULT_ONCE".into(), marker.clone().into()),
    ])?;
    std::fs::remove_file(&marker)?;
    Ok((stt, pcm, marker, marker_dir))
}

/// 체인의 제공자 타임아웃: 체인은 future 를 버린 뒤 토큰을 켠다. 그래도 멈춘 워커가 죽어 다음 전사가
/// 곧바로 된다(죽이지 않으면 멈춘 실행 뒤에 줄 서서 GPU 기한 60초를 기다린다).
fn chain_timeout_stops_the_hung_worker() -> Result<(), Failed> {
    let (stt, pcm, marker, _dir) = hang_after_load()?;
    let provider: Arc<dyn SttProvider> = Arc::new(stt.clone());
    let chain = SttChain::new(vec![ChainEntry::new(
        provider,
        Some(Duration::from_secs(2)),
    )]);
    let rt = runtime();
    let started = Instant::now();
    let outcome = rt.block_on(chain.transcribe(&korean_request(&pcm), None, &CancelToken::new()));
    println!(
        "chain outcome after {:?}: {:?}",
        started.elapsed(),
        outcome.output
    );
    if !marker.exists() {
        return Err("the fault never fired".into());
    }
    if !matches!(
        outcome.output,
        SttOutput::Failed {
            reason: FallbackReason::Failed(talkloft_core::ErrorKind::Timeout)
        }
    ) {
        return Err(format!("expected a timeout, got {:?}", outcome.output).into());
    }
    // 다음 전사는 새 워커에서 모델을 다시 올리고 준비 운전까지 한다. 바쁜 기기에서는 그것만 2초를 넘으므로
    // (whisper-small 4초), 같은 제공자에 넉넉한 제한을 둔다. 멈춘 워커가 살아 있으면 그 뒤에 줄 서서 이 제한에
    // 걸리고, 아래 20초 검사도 그것을 본다.
    let next_chain = SttChain::new(vec![ChainEntry::new(
        Arc::new(stt) as Arc<dyn SttProvider>,
        Some(Duration::from_secs(30)),
    )]);
    let next_started = Instant::now();
    let next = rt.block_on(next_chain.transcribe(&korean_request(&pcm), None, &CancelToken::new()));
    let took = next_started.elapsed();
    println!("next chain run took {took:?}: {:?}", next.output);
    if !matches!(next.output, SttOutput::Provider { .. }) || took > Duration::from_secs(20) {
        return Err(format!(
            "the hung worker was not stopped: {:?} after {took:?}",
            next.output
        )
        .into());
    }
    Ok(())
}

/// 체인은 성공한 뒤에도 토큰을 켠다. 끝난 전사의 토큰으로 워커를 죽이면 매 발화가 모델을 다시 올린다.
#[cfg(unix)]
fn chain_success_keeps_the_worker() -> Result<(), Failed> {
    let (stt, pcm) = load_stt(Vec::new())?;
    let before = child_pids();
    let provider: Arc<dyn SttProvider> = Arc::new(stt);
    let chain = SttChain::new(vec![ChainEntry::new(
        provider,
        Some(Duration::from_secs(30)),
    )]);
    let rt = runtime();
    for _ in 0..2 {
        let outcome =
            rt.block_on(chain.transcribe(&korean_request(&pcm), None, &CancelToken::new()));
        if !matches!(outcome.output, SttOutput::Provider { .. }) {
            return Err(format!("chain failed: {:?}", outcome.output).into());
        }
        // 감시 작업이 토큰을 볼 시간을 준다.
        rt.block_on(async { tokio::time::sleep(Duration::from_millis(200)).await });
    }
    let after = child_pids();
    println!("workers before {before:?}, after {after:?}");
    if before.len() != 1 || before != after {
        return Err(format!("worker changed: {before:?} -> {after:?}").into());
    }
    Ok(())
}

/// 검증 기록이 있는 카탈로그 모델: `SttResult` 가 카탈로그 id·리비전·소문자 양자화·검증한 sha256 앞 12자·
/// 장치를 싣는다. `model_path` 모델은 리비전·양자화·해시가 없다.
fn stt_result_carries_the_verified_catalog_file() -> Result<(), Failed> {
    let (model_path, wav) = model_and_wav().ok_or("model not set")?;
    let catalog = Catalog::builtin()
        .model("whisper-small")
        .ok_or("no whisper-small")?;
    let file = catalog.file(None).ok_or("no default quant")?;
    if std::fs::metadata(&model_path)?.len() != file.size_bytes {
        println!("TALKLOFT_TEST_MODEL is not whisper-small Q8_0: skipped");
        return Ok(());
    }
    let data = tempfile::tempdir()?;
    let store = ModelStore::new(data.path());
    let target = store.file_path(catalog, file);
    std::fs::create_dir_all(target.parent().unwrap())?;
    std::fs::hard_link(&model_path, &target)
        .or_else(|_| std::fs::copy(&model_path, &target).map(|_| ()))?;
    // 검증하기 전에는 올리지 않는다.
    if ModelSpec::from_catalog(&store, catalog, None).is_ok() {
        return Err("loaded a catalog file before verifying it".into());
    }
    let outcome = store.verify(catalog, file)?;
    println!("verify: {outcome:?}");
    let spec = ModelSpec::from_catalog(&store, catalog, None)?;
    let engine = EngineSupervisor::with_options(SupervisorOptions {
        gpu_allowed: true,
        worker_env: Vec::new(),
    });
    let stt = TranscribeCppStt::load(engine, spec).map_err(|e| format!("load failed: {e}"))?;
    let pcm = read_wav(&wav);
    let result = runtime().block_on(stt.transcribe(korean_request(&pcm), CancelToken::new()))?;
    println!(
        "model={} revision={:?} quant={:?} sha256_prefix={:?} device={:?}",
        result.model, result.revision, result.quant, result.sha256_prefix, result.device
    );
    let expected = (
        "whisper-small",
        Some(catalog.revision.clone()),
        Some("q8_0".to_string()),
        Some(file.sha256[..12].to_string()),
    );
    if (
        result.model.as_str(),
        result.revision.clone(),
        result.quant.clone(),
        result.sha256_prefix.clone(),
    ) != expected
    {
        return Err(format!("unexpected provenance {result:?}").into());
    }
    if !matches!(result.device.as_deref(), Some("gpu" | "cpu")) {
        return Err(format!("no device: {result:?}").into());
    }

    let (path_stt, _) = load_stt(Vec::new())?;
    let unverified =
        runtime().block_on(path_stt.transcribe(korean_request(&pcm), CancelToken::new()))?;
    if unverified.revision.is_some()
        || unverified.quant.is_some()
        || unverified.sha256_prefix.is_some()
    {
        return Err(format!("model_path result claims a catalog file: {unverified:?}").into());
    }
    Ok(())
}

/// 규칙 4: 부모 환경의 `TRANSCRIBE_DUMP_DIR`(main 에서 켬)가 워커에 닿지 않아 아무 파일도 생기지 않는다.
fn no_tensor_dump_reaches_the_disk() -> Result<(), Failed> {
    let (stt, pcm) = load_stt(Vec::new())?;
    stt.transcribe_blocking(&korean_request(&pcm))?;
    let written: Vec<_> = std::fs::read_dir(dump_dir())?.collect();
    println!("{} entries in {}", written.len(), dump_dir().display());
    if !written.is_empty() {
        return Err(format!("the worker dumped {} files", written.len()).into());
    }
    Ok(())
}
