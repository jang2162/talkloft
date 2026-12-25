//! 로그 설정 시험 (logging.md, D-24). 가짜 시계와 임시 폴더로 돈다.
//!
//! 전역 구독자·패닉 훅은 프로세스 하나에 하나뿐이라, 그 둘을 거는 [`logging::init`] 시험은 이 시험 바이너리를
//! 자식 프로세스로 다시 띄워 확인한다(`*_child` 시험은 자식 전용이라 `#[ignore]`).

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jiff::Zoned;
use talkloft_config::config_file::{LogLevel, LoggingConfig};
use talkloft_config::settings::{ExportFile, Part};
use talkloft_core::Sensitive;
use talkloft_runtime::logging::{
    self, Clock, DiagnosticsInput, LogKind, LogOptions, SettingsCopy, plan_diagnostics,
    replace_diagnostics, write_diagnostics,
};
use talkloft_runtime::settings::UnreadableKind;

/// 이 문자열이 일반 로그 어디에서도 보이면 내용이 샌 것이다.
const CANARY: &str = "카나리아-c4f1e9 받아쓴 비밀 문장";
const CANARY_MARK: &str = "c4f1e9";

struct FakeClock(Mutex<Zoned>);

impl FakeClock {
    fn at(rfc3339: &str) -> Arc<Self> {
        Arc::new(Self(Mutex::new(zoned(rfc3339))))
    }

    fn set(&self, rfc3339: &str) {
        *self.0.lock().unwrap() = zoned(rfc3339);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Zoned {
        self.0.lock().unwrap().clone()
    }
}

fn zoned(rfc3339: &str) -> Zoned {
    rfc3339
        .parse::<jiff::Timestamp>()
        .unwrap()
        .to_zoned(jiff::tz::TimeZone::UTC)
}

fn ts(rfc3339: &str) -> jiff::Timestamp {
    rfc3339.parse().unwrap()
}

fn config(level: LogLevel, content_debug_until: Option<&str>) -> LoggingConfig {
    LoggingConfig {
        level,
        content_debug_until: content_debug_until.map(str::to_owned),
        ..LoggingConfig::default()
    }
}

/// 폴더 안 파일 이름과 내용(하위 폴더는 보지 않는다).
fn files(dir: &Path) -> Vec<(String, String)> {
    let mut out: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, fs::read_to_string(&p).unwrap())
        })
        .collect();
    out.sort();
    out
}

fn names(dir: &Path) -> BTreeSet<String> {
    files(dir).into_iter().map(|(name, _)| name).collect()
}

fn content_of(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// 비차단 쓰기는 별도 스레드가 하므로, 날짜를 넘기기 전에 앞 줄이 파일에 닿을 때까지 기다린다.
fn wait_for(path: &Path, needle: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if fs::read_to_string(path).is_ok_and(|c| c.contains(needle)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{} 에 {needle:?} 가 쓰이지 않았다", path.display());
}

fn log_canary_every_way() {
    let s = Sensitive::from(CANARY);
    tracing::info!(text = ?s, "debug field");
    tracing::info!(text = %s, "display field");
    tracing::info!("inline display {s} debug {s:?}");
    tracing::debug!(?s, "debug shorthand");
    tracing::debug!(%s, "display shorthand");
    tracing::trace!(nested = ?Some(vec![s.clone()]), "nested");
    tracing::warn!(target: "talkloft_core::trace", text = ?s, "other target");
    let span = tracing::info_span!("utterance", text = ?s, len = s.char_len());
    let _entered = span.enter();
    tracing::info!("inside span");
    tracing::error!(len = s.char_len(), "metadata only marker-ok");
}

#[test]
fn canary_never_reaches_general_log_at_any_level() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("logs");
    let clock = FakeClock::at("2026-10-14T09:00:00Z");
    let options = LogOptions::new(LogKind::Cli, &logs, &config(LogLevel::Trace, None));
    let (dispatch, logging) = logging::build(options, clock).unwrap();
    tracing::dispatcher::with_default(&dispatch, log_canary_every_way);
    drop(dispatch);
    drop(logging);

    let general = content_of(&logs, "cli-20261014.log");
    // 로그가 실제로 쓰였는지(빈 파일이면 아래 검사는 아무것도 증명하지 못한다).
    assert!(general.contains("marker-ok"), "{general}");
    assert!(general.contains("inside span"), "{general}");
    assert!(general.contains("<redacted len="), "{general}");
    for (name, content) in files(&logs) {
        assert!(
            !content.contains(CANARY_MARK),
            "{name} 에 내용이 샜다:\n{content}"
        );
    }
}

#[test]
fn content_debug_mode_writes_content_only_to_content_log() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("logs");
    let clock = FakeClock::at("2026-10-14T09:00:00Z");
    let options = LogOptions::new(
        LogKind::App,
        &logs,
        &config(LogLevel::Trace, Some("2026-10-14T10:00:00Z")),
    );
    let (dispatch, logging) = logging::build(options, clock.clone()).unwrap();
    let content = logging.content();
    assert!(content.is_active());
    tracing::dispatcher::with_default(&dispatch, || {
        log_canary_every_way();
        content.record("01JABCDEF", "stt", &Sensitive::from(CANARY));
    });
    // 끝난 뒤의 기록은 버린다.
    clock.set("2026-10-14T10:00:01Z");
    assert!(!content.is_active());
    content.record("01JLATE", "stt", &Sensitive::from("늦은-기록-9d2a"));
    drop(dispatch);
    drop(content);
    drop(logging);

    let content_log = content_of(&logs, "content-20261014.log");
    assert!(content_log.contains(CANARY), "{content_log}");
    assert!(content_log.contains("01JABCDEF"), "{content_log}");
    assert!(!content_log.contains("9d2a"), "{content_log}");
    let general = content_of(&logs, "app-20261014.log");
    assert!(general.contains("marker-ok"), "{general}");
    for (name, content) in files(&logs) {
        if name != "content-20261014.log" {
            assert!(
                !content.contains(CANARY_MARK),
                "{name} 에 내용이 샜다:\n{content}"
            );
        }
    }
}

#[test]
fn content_log_is_not_created_when_mode_is_off() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("logs");
    let clock = FakeClock::at("2026-10-14T09:00:00Z");
    // 지난 시각이면 꺼져 있다.
    let options = LogOptions::new(
        LogKind::App,
        &logs,
        &config(LogLevel::Info, Some("2026-10-14T08:00:00Z")),
    );
    let (dispatch, logging) = logging::build(options, clock).unwrap();
    let content = logging.content();
    assert!(!content.is_active());
    tracing::dispatcher::with_default(&dispatch, || {
        content.record("01JABCDEF", "stt", &Sensitive::from(CANARY));
    });
    drop(dispatch);
    drop(content);
    drop(logging);
    assert_eq!(
        names(&logs),
        BTreeSet::from(["app-20261014.log".to_owned()])
    );
}

#[test]
fn turning_off_with_a_long_past_end_keeps_the_open_content_log() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("logs");
    let clock = FakeClock::at("2026-10-14T09:00:00Z");
    let options = LogOptions::new(
        LogKind::App,
        &logs,
        &config(LogLevel::Info, Some("2026-10-14T10:00:00Z")),
    );
    let (dispatch, logging) = logging::build(options, clock.clone()).unwrap();
    let content = logging.content();
    let path = logs.join("content-20261014.log");
    clock.set("2026-10-14T09:05:00Z");
    content.record("01JFIRST", "stt", &Sensitive::from("첫-세션-4a1c"));
    wait_for(&path, "4a1c");

    // 사람이 끝 시각을 24시간보다 더 과거로 고쳐 껐다. 마지막 기록보다 먼저 꺼졌을 수는 없으므로 지우지 않는다.
    clock.set("2026-10-14T09:30:00Z");
    logging.apply_config(&config(LogLevel::Info, Some("2026-10-01T00:00:00Z")));
    assert!(!content.is_active());
    assert!(path.exists(), "쓰고 있던 내용 로그가 지워졌다");

    // 같은 날 다시 켜면 같은 파일에 이어 쓴다. 지워진 파일에 써서 조용히 사라지면 안 된다.
    clock.set("2026-10-14T09:40:00Z");
    logging.apply_config(&config(LogLevel::Info, Some("2026-10-14T11:00:00Z")));
    content.record("01JSECOND", "stt", &Sensitive::from("둘째-세션-8b2d"));
    drop(dispatch);
    drop(content);
    drop(logging);
    let content_log = content_of(&logs, "content-20261014.log");
    assert!(
        content_log.contains("4a1c") && content_log.contains("8b2d"),
        "{content_log}"
    );
}

#[test]
fn reloaded_config_turns_content_mode_on_and_off() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("logs");
    fs::create_dir_all(&logs).unwrap();
    // 앞 세션의 내용 로그. 시작할 때(09:00)는 마지막으로 쓴 지 24시간이 안 됐다.
    let earlier = logs.join("content-20261013.log");
    fs::write(&earlier, "{}\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&earlier)
        .unwrap()
        .set_modified(ts("2026-10-13T10:00:00Z").into())
        .unwrap();
    let clock = FakeClock::at("2026-10-14T09:00:00Z");
    let options = LogOptions::new(LogKind::App, &logs, &config(LogLevel::Info, None));
    let (dispatch, logging) = logging::build(options, clock.clone()).unwrap();
    let content = logging.content();
    assert!(!content.is_active());
    assert!(earlier.exists());

    // 설정 창이 끝 시각을 넣고 설정을 다시 읽었다. 그 사이 앞 세션 파일은 24시간이 지나 지운다.
    clock.set("2026-10-14T10:30:00Z");
    let warnings = logging.apply_config(&config(LogLevel::Info, Some("2026-10-14T11:30:00Z")));
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(content.is_active());
    assert_eq!(content.until(), Some(ts("2026-10-14T11:30:00Z")));
    assert!(!earlier.exists(), "{:?}", names(&logs));
    content.record("01JRELOAD", "stt", &Sensitive::from(CANARY));

    // 읽을 수 없는 값이면 끄고, 값은 싣지 않는다.
    let warnings = logging.apply_config(&config(LogLevel::Info, Some("내일 오후 3시")));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(!warnings[0].contains("오후"), "{warnings:?}");
    assert!(!content.is_active());
    content.record("01JOFF", "stt", &Sensitive::from("꺼진-뒤-기록-7e1b"));

    // 다시 켰다가 값을 지우면 꺼진다.
    logging.apply_config(&config(LogLevel::Info, Some("2026-10-14T11:30:00Z")));
    assert!(content.is_active());
    assert!(
        logging
            .apply_config(&config(LogLevel::Info, None))
            .is_empty()
    );
    assert!(!content.is_active());

    drop(dispatch);
    drop(content);
    drop(logging);
    let content_log = content_of(&logs, "content-20261014.log");
    assert!(content_log.contains("01JRELOAD"), "{content_log}");
    assert!(!content_log.contains("7e1b"), "{content_log}");
}

#[test]
fn files_rotate_by_date_and_rotation_prunes_old_files() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("logs");
    fs::create_dir_all(&logs).unwrap();
    // 시작할 때 7일 창(10-08..10-14) 밖이라 지운다.
    fs::write(logs.join("cli-20261001.log"), "old\n").unwrap();
    fs::write(logs.join("crash-20261007-101010.log"), "old crash\n").unwrap();
    // 시작할 때는 창 안이고, 다음 날로 넘어가면 창(10-09..10-15) 밖이 된다.
    fs::write(logs.join("app-20261008.log"), "edge\n").unwrap();
    // 이 모듈이 다루지 않는 파일은 그대로 둔다.
    fs::write(logs.join("notes.txt"), "keep\n").unwrap();

    let clock = FakeClock::at("2026-10-14T23:59:59Z");
    let options = LogOptions::new(LogKind::Cli, &logs, &config(LogLevel::Info, None));
    let (dispatch, logging) = logging::build(options, clock.clone()).unwrap();
    assert_eq!(
        names(&logs),
        BTreeSet::from(["app-20261008.log", "cli-20261014.log", "notes.txt"].map(str::to_owned))
    );

    tracing::dispatcher::with_default(&dispatch, || tracing::info!("day-one-line"));
    wait_for(&logs.join("cli-20261014.log"), "day-one-line");
    clock.set("2026-10-15T00:00:01Z");
    tracing::dispatcher::with_default(&dispatch, || tracing::info!("day-two-line"));
    drop(dispatch);
    drop(logging);

    let day_one = content_of(&logs, "cli-20261014.log");
    let day_two = content_of(&logs, "cli-20261015.log");
    assert!(day_one.contains("day-one-line") && !day_one.contains("day-two-line"));
    assert!(day_two.contains("day-two-line") && !day_two.contains("day-one-line"));
    assert_eq!(
        names(&logs),
        BTreeSet::from(["cli-20261014.log", "cli-20261015.log", "notes.txt"].map(str::to_owned))
    );
}

#[test]
fn level_follows_config_and_directives_override_it() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("logs");
    let clock = FakeClock::at("2026-10-14T09:00:00Z");

    let options = LogOptions::new(LogKind::App, &logs, &config(LogLevel::Info, None));
    let (dispatch, logging) = logging::build(options, clock.clone()).unwrap();
    tracing::dispatcher::with_default(&dispatch, || {
        tracing::info!("info-visible");
        tracing::debug!("debug-hidden");
    });
    drop(dispatch);
    drop(logging);
    let log = content_of(&logs, "app-20261014.log");
    assert!(
        log.contains("info-visible") && !log.contains("debug-hidden"),
        "{log}"
    );

    // `TALKLOFT_LOG` 의 값과 같은 문법이다.
    let options = LogOptions::new(LogKind::Mcp, &logs, &config(LogLevel::Info, None))
        .with_directives(Some("warn,custom_target=debug".to_owned()));
    let (dispatch, logging) = logging::build(options, clock).unwrap();
    tracing::dispatcher::with_default(&dispatch, || {
        tracing::info!("plain-info-hidden");
        tracing::debug!(target: "custom_target", "target-debug-visible");
    });
    drop(dispatch);
    drop(logging);
    let log = content_of(&logs, "mcp-20261014.log");
    assert!(
        log.contains("target-debug-visible") && !log.contains("plain-info-hidden"),
        "{log}"
    );
}

/// ONNX 런타임(`ort`)은 Silero VAD 세션을 만들 때마다 `info` 를 수천 줄 남긴다. 설정 수준이 `info` 이상이어도
/// `ort` 는 `warn` 까지만 남기고, `TALKLOFT_LOG` 가 `ort` 를 직접 고르면 그 값을 따른다.
#[test]
fn ort_is_capped_at_warn_unless_directives_name_it() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = FakeClock::at("2026-10-14T09:00:00Z");
    let run = |name: &str, level: LogLevel, directives: Option<&str>| {
        let logs = tmp.path().join(name);
        let options = LogOptions::new(LogKind::App, &logs, &config(level, None))
            .with_directives(directives.map(str::to_owned));
        let (dispatch, logging) = logging::build(options, clock.clone()).unwrap();
        tracing::dispatcher::with_default(&dispatch, || {
            tracing::info!(target: "ort::logging", "ort-info");
            tracing::warn!(target: "ort::logging", "ort-warn");
            tracing::info!(target: "ort::session", "ort-session-info");
            tracing::debug!(target: "talkloft_core", "core-debug");
            tracing::info!("plain-info");
        });
        drop(dispatch);
        drop(logging);
        content_of(&logs, "app-20261014.log")
    };

    for level in [LogLevel::Info, LogLevel::Debug, LogLevel::Trace] {
        let log = run(&format!("{level:?}"), level, None);
        assert!(!log.contains("ort-info"), "{level:?}: {log}");
        assert!(
            log.contains("ort-warn") && log.contains("plain-info"),
            "{level:?}: {log}"
        );
    }
    // 설정 수준이 `warn` 보다 낮으면 `ort` 만 올려 주지 않는다.
    let log = run("error", LogLevel::Error, None);
    assert!(!log.contains("ort-warn"), "{log}");

    let log = run("env-debug", LogLevel::Info, Some("debug"));
    assert!(
        log.contains("core-debug") && !log.contains("ort-info"),
        "{log}"
    );
    assert!(log.contains("ort-warn"), "{log}");
    // 숫자로 쓴 전역 수준(`tracing` 은 0=off … 5=trace 로 읽는다)도 같다.
    let log = run("env-4", LogLevel::Info, Some("4"));
    assert!(
        log.contains("core-debug") && !log.contains("ort-info") && log.contains("ort-warn"),
        "{log}"
    );
    let log = run("env-1", LogLevel::Info, Some("1"));
    assert!(
        !log.contains("ort-warn") && !log.contains("plain-info"),
        "{log}"
    );
    let log = run("env-ort", LogLevel::Info, Some("warn,ort=info"));
    assert!(
        log.contains("ort-info") && !log.contains("plain-info"),
        "{log}"
    );
    // 지시문의 전역 수준(대상 없는 수준, 마지막 것)이 `warn` 보다 낮으면 그것을 따른다. 전역 수준이 없으면
    // `ort` 는 어느 지시에도 걸리지 않아 꺼져 있다.
    for directives in ["error", "off", "info,error", "talkloft_core=debug"] {
        let log = run(
            &format!("env-{directives}"),
            LogLevel::Info,
            Some(directives),
        );
        assert!(!log.contains("ort-warn"), "{directives}: {log}");
    }
    let log = run("env-core", LogLevel::Info, Some("talkloft_core=debug"));
    assert!(log.contains("core-debug"), "{log}");
    // 하위 대상 하나만 고르면 그 대상만 풀리고 나머지 `ort` 는 `warn` 이다.
    let log = run("env-sub", LogLevel::Info, Some("info,ort::logging=info"));
    assert!(
        log.contains("ort-info") && !log.contains("ort-session-info"),
        "{log}"
    );
}

#[test]
fn invalid_settings_fall_back_and_are_reported_without_values() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("logs");
    let clock = FakeClock::at("2026-10-14T09:00:00Z");
    let options = LogOptions::new(
        LogKind::App,
        &logs,
        &config(LogLevel::Info, Some("내일 오후 3시")),
    )
    .with_directives(Some("not a [valid filter".to_owned()));
    let (dispatch, logging) = logging::build(options, clock).unwrap();
    assert!(!logging.content().is_active());
    assert_eq!(logging.warnings().len(), 2, "{:?}", logging.warnings());
    tracing::dispatcher::with_default(&dispatch, || {
        logging.emit_warnings();
        tracing::info!("still-info");
        tracing::debug!("debug-hidden");
    });
    drop(dispatch);
    drop(logging);
    let log = content_of(&logs, "app-20261014.log");
    assert!(
        log.contains("still-info") && !log.contains("debug-hidden"),
        "{log}"
    );
    assert!(log.contains("content_debug_until"), "{log}");
    assert!(log.contains("TALKLOFT_LOG"), "{log}");
    assert!(
        !log.contains("오후 3시"),
        "설정 값은 로그에 싣지 않는다: {log}"
    );
}

// --- 자식 프로세스 ---

const CHILD_ENV: &str = "TALKLOFT_TEST_CHILD";
const CHILD_DIR_ENV: &str = "TALKLOFT_TEST_CHILD_DIR";

fn run_child(test: &str, dir: &Path) -> Output {
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            test,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, test)
        .env(CHILD_DIR_ENV, dir)
        .env_remove("TALKLOFT_LOG")
        .output()
        .unwrap()
}

/// 자식으로 불렸을 때만 로그 폴더를 돌려준다.
fn child_dir(test: &str) -> Option<PathBuf> {
    (std::env::var(CHILD_ENV).ok()? == test)
        .then(|| std::env::var_os(CHILD_DIR_ENV).unwrap().into())
}

/// 시험 실행기 자신이 표준 출력에 쓰는 줄.
fn is_harness_line(line: &str) -> bool {
    line.is_empty()
        || line.starts_with("running ")
        || line.starts_with("test ")
        || line.starts_with("test result:")
        || line == "successes:"
        || line == "failures:"
        || line.starts_with("    ")
        || line.starts_with("---- ")
}

#[test]
#[ignore = "자식 프로세스 전용: mcp_never_writes_to_stdout 이 띄운다"]
fn mcp_child() {
    let Some(dir) = child_dir("mcp_child") else {
        return;
    };
    // 표준 오류를 달라고 해도 mcp 는 파일에만 쓴다.
    let options =
        LogOptions::new(LogKind::Mcp, &dir, &config(LogLevel::Trace, None)).with_stderr(true);
    let _logging = logging::init(options).unwrap();
    tracing::info!("mcp-marker-info");
    tracing::trace!(text = ?Sensitive::from(CANARY), "mcp-marker-trace");
    tracing::error!("mcp-marker-error");
}

#[test]
fn mcp_never_writes_to_stdout() {
    let tmp = tempfile::tempdir().unwrap();
    let output = run_child("mcp_child", tmp.path());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("test mcp_child ... ok"),
        "자식 시험이 돌지 않았다:\n{stdout}"
    );
    for line in stdout.lines() {
        assert!(
            is_harness_line(line),
            "표준 출력에 로그가 섞였다: {line:?}\n{stdout}"
        );
    }
    assert!(!stdout.contains("mcp-marker"), "{stdout}");
    assert!(
        !stderr.contains("mcp-marker"),
        "mcp 는 파일에만 쓴다:\n{stderr}"
    );
    let log = files(tmp.path())
        .into_iter()
        .find(|(name, _)| name.starts_with("mcp-") && name.ends_with(".log"))
        .map(|(_, content)| content)
        .expect("mcp 로그 파일");
    assert!(
        log.contains("mcp-marker-info") && log.contains("mcp-marker-error"),
        "{log}"
    );
    assert!(!log.contains(CANARY_MARK), "{log}");
}

const CONTENT_OPEN_WARNING: &str = "내용 디버그 로그 파일을 열 수 없다";

#[test]
#[ignore = "자식 프로세스 전용: unopenable_content_log_warns_once 가 띄운다"]
fn content_open_failure_child() {
    let Some(dir) = child_dir("content_open_failure_child") else {
        return;
    };
    // 오늘 내용 로그 자리에 폴더가 있어 파일을 열 수 없다. `init` 은 실제 시계를 쓰므로, 여기서 날짜를 잰 뒤 자정을
    // 넘겨도 막혀 있도록 다음 날 자리도 막는다.
    let today = Zoned::now().date();
    for date in [today, today.tomorrow().unwrap()] {
        let name = format!("content-{}.log", date.strftime("%Y%m%d"));
        fs::create_dir_all(dir.join(name)).unwrap();
    }
    let options = LogOptions::new(
        LogKind::App,
        &dir,
        &config(LogLevel::Info, Some("2999-01-01T00:00:00Z")),
    );
    let logging = logging::init(options).unwrap();
    let content = logging.content();
    assert!(content.is_active());
    for _ in 0..3 {
        content.record("01JOPENFAIL", "stt", &Sensitive::from(CANARY));
    }
    tracing::info!("after-records-marker");
}

#[test]
fn unopenable_content_log_warns_once() {
    let tmp = tempfile::tempdir().unwrap();
    let output = run_child("content_open_failure_child", tmp.path());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("test content_open_failure_child ... ok"),
        "자식 시험이 돌지 않았다:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let log = files(tmp.path())
        .into_iter()
        .find(|(name, _)| name.starts_with("app-"))
        .map(|(_, content)| content)
        .expect("앱 로그 파일");
    assert!(log.contains("after-records-marker"), "{log}");
    assert_eq!(log.matches(CONTENT_OPEN_WARNING).count(), 1, "{log}");
    assert!(!log.contains(CANARY_MARK), "{log}");
}

#[test]
#[ignore = "자식 프로세스 전용: panic_hook_writes_crash_file 이 띄운다"]
fn panic_child() {
    let Some(dir) = child_dir("panic_child") else {
        return;
    };
    let options = LogOptions::new(LogKind::Cli, &dir, &config(LogLevel::Info, None));
    let _logging = logging::init(options).unwrap();
    for i in 0..250 {
        tracing::info!("recent-line-{i:03}");
        // 직전 200줄(050..249) 안에 들도록 중간에 찍는다. 앞에 찍으면 밀려나 아무것도 검사하지 못한다.
        if i == 200 {
            let s = Sensitive::from(CANARY);
            tracing::info!(text = ?s, shown = %s, "with-canary");
        }
    }
    panic!("boom-marker {}", 42);
}

#[test]
fn panic_hook_writes_crash_file() {
    let tmp = tempfile::tempdir().unwrap();
    let output = run_child("panic_child", tmp.path());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !output.status.success(),
        "자식이 패닉하지 않았다:\n{stdout}"
    );
    assert!(
        stdout.contains("test panic_child ... FAILED"),
        "자식 시험이 돌지 않았다:\n{stdout}"
    );

    let crashes: Vec<_> = files(tmp.path())
        .into_iter()
        .filter(|(name, _)| name.starts_with("crash-") && name.ends_with(".log"))
        .collect();
    assert_eq!(crashes.len(), 1, "{:?}", names(tmp.path()));
    let (name, crash) = &crashes[0];
    // crash-YYYYMMDD-HHMMSS.log
    assert_eq!(name.len(), "crash-20261014-093000.log".len(), "{name}");
    assert!(crash.contains("boom-marker 42"), "{crash}");
    assert!(crash.contains("logging.rs:"), "패닉 위치: {crash}");
    assert!(crash.contains("backtrace"), "{crash}");
    // 직전 200줄 = 051..249(199줄) + 카나리아 줄. 050 은 밀려났다.
    assert!(crash.contains("recent-line-051"), "{crash}");
    assert!(crash.contains("recent-line-249"), "{crash}");
    assert!(!crash.contains("recent-line-050"), "{crash}");
    // 카나리아 줄이 직전 줄에 실제로 실렸고, 내용은 가려져 있다.
    let canary_line = crash
        .lines()
        .find(|l| l.contains("with-canary"))
        .unwrap_or_else(|| panic!("카나리아 줄이 직전 200줄에 없다:\n{crash}"));
    assert!(canary_line.contains("<redacted len="), "{canary_line}");
    assert!(!crash.contains(CANARY_MARK), "{crash}");
}

// --- 진단 정보 ---

/// 진단 zip 에 들어가면 안 되는 평문 키(표식 `5b7c`)를 리뷰가 든 형태마다 하나씩 둔다.
const CONFIG_WITH_PLAINTEXT_KEYS: &str = "\
version: 1
llm:
  providers:
    openai:
      api_key: keychain:openai
    local:
      api_key: sk-plaintext-5b7c
      api-key: \"sk-quoted-5b7c\"
    flow: {kind: openai, api_key: sk-flow-5b7c}
    proxy:
      base_url: https://proxy.example.com/v1?key=sk-url-5b7c
    anchored: &k sk-anchor-5b7c
    aliased:
      api_key: *k
    dq:
      api_key: \"sk-dq-5b7c
        more-5b7c\"
    plain:
      api_key: sk-multi-5b7c
        more-5b7c
    commented:
      api_key: keychain:x # sk-comment-5b7c
hotkeys:
  record:
    keys: cmd+shift+space
";

struct DiagnosticsFixture {
    _tmp: tempfile::TempDir,
    data_dir: PathBuf,
}

/// 설정 DB를 내보낸 사본. 내보내기는 이미 가리지만, 진단 사본은 그 위에서 한 번 더 거른다 — 그 거르기를 보려고
/// 가리지 않은 평문 키가 든 글을 사본으로 넣는다.
fn exported_settings() -> SettingsCopy {
    let file = |part, text: &str| ExportFile {
        part,
        text: text.to_owned(),
    };
    SettingsCopy::Exported(vec![
        file(Part::Config, CONFIG_WITH_PLAINTEXT_KEYS),
        // YAML 로 읽을 수 없는 사본. 확인할 수 없으니 통째로 빠져야 한다.
        file(
            Part::Profiles,
            "version: 1\napi_key: [sk-broken-5b7c\n  : :\n",
        ),
        file(Part::Dictionary, "version: 1\n"),
        file(Part::PromptRules, "규칙\n"),
        file(Part::PromptStyles, "version: 1\ntoken: sk-style-5b7c\n"),
    ])
}

fn diagnostics_fixture() -> DiagnosticsFixture {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    let logs = data_dir.join("logs");
    for dir in [logs.clone(), data_dir.join("audio")] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::write(data_dir.join("settings.db"), "sqlite").unwrap();
    fs::write(data_dir.join("talkloft.db"), "sqlite").unwrap();
    fs::write(data_dir.join("talkloft.db-wal"), "wal").unwrap();
    fs::write(data_dir.join("audio/0001.wav"), "RIFF").unwrap();
    fs::write(logs.join("cli-20261014.log"), "today\n").unwrap();
    fs::write(logs.join("app-20261008.log"), "seven days\n").unwrap();
    fs::write(logs.join("app-20261007.log"), "eight days\n").unwrap();
    fs::write(logs.join("crash-20261001-101010.log"), "crash\n").unwrap();
    fs::write(logs.join("content-20261014.log"), CANARY).unwrap();
    fs::write(logs.join("notes.txt"), "not a log\n").unwrap();
    DiagnosticsFixture {
        _tmp: tmp,
        data_dir,
    }
}

fn diagnostics_input(f: &DiagnosticsFixture, include_content_logs: bool) -> DiagnosticsInput {
    DiagnosticsInput {
        logs_dir: f.data_dir.join("logs"),
        settings: exported_settings(),
        system: vec![
            ("os".to_owned(), "macos".to_owned()),
            ("app_version".to_owned(), "0.1.0".to_owned()),
        ],
        include_content_logs,
        today: jiff::civil::date(2026, 10, 14),
    }
}

fn zip_entries(path: &Path) -> Vec<(String, String)> {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut out = Vec::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        out.push((file.name().unwrap().into_owned(), text));
    }
    out.sort();
    out
}

#[test]
fn diagnostics_plan_lists_entries_before_export() {
    let f = diagnostics_fixture();
    let plan = plan_diagnostics(&diagnostics_input(&f, false)).unwrap();
    let planned: Vec<_> = plan
        .entries
        .iter()
        .map(|e| e.archive_path.as_str())
        .collect();
    assert_eq!(
        planned,
        [
            "config/config.yaml",
            "config/dictionary.yaml",
            "config/profiles.yaml.withheld.txt",
            "config/prompts/rules.md",
            "config/prompts/styles.yaml",
            "logs/app-20261008.log",
            "logs/cli-20261014.log",
            "logs/crash-20261001-101010.log",
            "system.txt",
        ]
    );
    // 내용 디버그 로그는 빠지지만, 사용자가 고를 수 있게 있다는 것은 알린다.
    assert_eq!(plan.available_content_logs.len(), 1);
    assert!(plan.excluded.iter().any(|e| e.contains("설정 DB 파일")));
    assert!(plan.excluded.iter().any(|e| e.contains("변경 기록")));

    let with_content = plan_diagnostics(&diagnostics_input(&f, true)).unwrap();
    assert!(
        with_content
            .entries
            .iter()
            .any(|e| e.archive_path == "logs/content-20261014.log")
    );
}

#[test]
fn diagnostics_export_writes_exactly_the_plan_and_masks_plaintext_keys() {
    let f = diagnostics_fixture();
    let plan = plan_diagnostics(&diagnostics_input(&f, false)).unwrap();
    let out = f.data_dir.join("diagnostics.zip");
    let summary = write_diagnostics(&plan, &out).unwrap();
    assert_eq!(summary.path, out);

    let entries = zip_entries(&out);
    let written: Vec<_> = entries.iter().map(|(name, _)| name.as_str()).collect();
    let planned: Vec<_> = plan
        .entries
        .iter()
        .map(|e| e.archive_path.as_str())
        .collect();
    assert_eq!(written, planned);
    for (name, text) in &entries {
        assert!(!text.contains(CANARY_MARK), "{name}");
        assert!(
            !text.contains("5b7c"),
            "{name} 에 평문 키가 남았다:\n{text}"
        );
    }
    let withheld = &entries
        .iter()
        .find(|(n, _)| n == "config/profiles.yaml.withheld.txt")
        .unwrap()
        .1;
    assert!(withheld.contains("넣지 않았습니다"), "{withheld}");
    let styles = &entries
        .iter()
        .find(|(n, _)| n == "config/prompts/styles.yaml")
        .unwrap()
        .1;
    assert!(styles.contains("token: <redacted>"), "{styles}");
    let config = &entries
        .iter()
        .find(|(n, _)| n == "config/config.yaml")
        .unwrap()
        .1;
    assert!(config.contains("api_key: keychain:openai"), "{config}");
    assert!(config.contains("keys: cmd+shift+space"), "{config}");
    assert!(config.contains("api_key: <redacted>"), "{config}");
    let system = &entries.iter().find(|(n, _)| n == "system.txt").unwrap().1;
    assert!(system.contains("os: macos"), "{system}");

    // 있는 파일을 덮어쓰지 않는다.
    assert!(write_diagnostics(&plan, &out).is_err());

    // 앱이 저장 대화 상자에서 승인한 경로는 덮어쓴다. 임시 파일은 남기지 않는다.
    fs::write(&out, "사람이 둔 파일").unwrap();
    let summary = replace_diagnostics(&plan, &out).unwrap();
    assert_eq!(summary.path, out);
    let replaced: Vec<_> = zip_entries(&out).into_iter().map(|(n, _)| n).collect();
    let planned: Vec<_> = plan
        .entries
        .iter()
        .map(|e| e.archive_path.clone())
        .collect();
    assert_eq!(replaced, planned);
    let leftovers: Vec<_> = fs::read_dir(&f.data_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".part"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    let with_content = plan_diagnostics(&diagnostics_input(&f, true)).unwrap();
    let out = f.data_dir.join("with-content.zip");
    write_diagnostics(&with_content, &out).unwrap();
    let content = zip_entries(&out)
        .into_iter()
        .find(|(n, _)| n == "logs/content-20261014.log")
        .unwrap()
        .1;
    assert_eq!(content, CANARY);
}

#[test]
fn a_missing_or_unreadable_settings_db_leaves_only_the_reason_kind() {
    let f = diagnostics_fixture();
    for (copy, expected) in [
        (SettingsCopy::Missing, "없습니다"),
        (
            SettingsCopy::Unreadable(UnreadableKind::TooNew),
            "읽지 못했습니다(새 버전의 설정)",
        ),
    ] {
        let mut input = diagnostics_input(&f, false);
        input.settings = copy;
        let plan = plan_diagnostics(&input).unwrap();
        let config: Vec<_> = plan
            .entries
            .iter()
            .filter(|e| e.archive_path.starts_with("config/"))
            .map(|e| e.archive_path.as_str())
            .collect();
        assert_eq!(config, ["config/settings.withheld.txt"]);
        let out = f.data_dir.join(format!("d-{expected}.zip"));
        write_diagnostics(&plan, &out).unwrap();
        let entries = zip_entries(&out);
        let notice = &entries
            .iter()
            .find(|(n, _)| n == "config/settings.withheld.txt")
            .unwrap()
            .1;
        assert!(notice.contains(expected), "{notice}");
    }
}
