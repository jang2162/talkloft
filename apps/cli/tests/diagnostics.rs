//! `talkloft diagnostics export` 와 CLI 로그 초기화를 실행 파일로 끝까지 돌리는 시험.
//!
//! 실행 파일은 `common::Sandbox` 로 띄운다(실제 데이터 폴더를 건드리지 않는다).

mod common;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Output;

use common::Sandbox;
use serde_json::Value;

struct Home {
    sandbox: Sandbox,
}

impl Home {
    fn new() -> Self {
        Self {
            sandbox: Sandbox::new(),
        }
    }

    fn path(&self) -> &Path {
        self.sandbox.path()
    }

    fn data_dir(&self) -> PathBuf {
        self.sandbox.data_dir()
    }

    fn talkloft(&self, args: &[&str]) -> Output {
        self.sandbox
            .command()
            .args(args)
            .current_dir(self.path())
            .output()
            .unwrap()
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// 표준 출력 전체가 JSON 값 하나여야 한다(규칙 13).
fn json(o: &Output) -> Value {
    assert!(o.status.success(), "stderr: {}", text(&o.stderr));
    serde_json::from_str(&text(&o.stdout)).unwrap_or_else(|e| panic!("{e}: {}", text(&o.stdout)))
}

fn zip_names(path: &Path) -> Vec<String> {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut names = Vec::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let mut sink = String::new();
        file.read_to_string(&mut sink).unwrap();
        names.push(file.name().unwrap().into_owned());
    }
    names
}

fn fixture(home: &Home) -> (PathBuf, PathBuf) {
    let config = home.path().join("cfg");
    let data = home.path().join("data");
    fs::create_dir_all(config.join("prompts")).unwrap();
    fs::create_dir_all(data.join("logs")).unwrap();
    fs::write(config.join("config.yaml"), "version: 1\n").unwrap();
    fs::write(config.join("prompts/rules.md"), "규칙\n").unwrap();
    fs::write(data.join("talkloft.db"), "sqlite").unwrap();
    let today = jiff::Zoned::now().date().strftime("%Y%m%d").to_string();
    fs::write(data.join(format!("logs/app-{today}.log")), "line\n").unwrap();
    fs::write(data.join(format!("logs/content-{today}.log")), "내용\n").unwrap();
    (config, data)
}

#[test]
fn dry_run_lists_without_creating_a_file() {
    let home = Home::new();
    let (config, data) = fixture(&home);
    let out = home.talkloft(&[
        "diagnostics",
        "export",
        "--dry-run",
        "--json",
        "--config-dir",
        config.to_str().unwrap(),
        "--data-dir",
        data.to_str().unwrap(),
    ]);
    let value = json(&out);
    let paths: Vec<_> = value["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["path"].as_str().unwrap().to_owned())
        .collect();
    let today = jiff::Zoned::now().date().strftime("%Y%m%d").to_string();
    assert_eq!(
        paths,
        [
            "config/config.yaml".to_owned(),
            "config/prompts/rules.md".to_owned(),
            format!("logs/app-{today}.log"),
            "system.txt".to_owned(),
        ]
    );
    assert_eq!(value["output"], Value::Null);
    assert_eq!(value["available_content_logs"], 1);
    let zips = fs::read_dir(home.path())
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "zip")
        })
        .count();
    assert_eq!(zips, 0);
}

fn zip_text(path: &Path, name: &str) -> String {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut file = archive.by_name(name).unwrap();
    let mut text = String::new();
    file.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn system_txt_lists_what_runtime_knows_without_paths() {
    let home = Home::new();
    let (config, data) = fixture(&home);
    fs::write(
        config.join("config.yaml"),
        "version: 1\nstt:\n  default: local\n  providers:\n    local:\n      type: transcribe_cpp\n      model: whisper-small\n      device: cpu\n",
    )
    .unwrap();
    let zip = home.path().join("out.zip");
    let out = home.talkloft(&[
        "diagnostics",
        "export",
        "--output",
        zip.to_str().unwrap(),
        "--config-dir",
        config.to_str().unwrap(),
        "--data-dir",
        data.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "stderr: {}", text(&out.stderr));
    let system = zip_text(&zip, "system.txt");
    for line in [
        "executable: talkloft (CLI)",
        "stt.local.model: whisper-small",
        "stt.local.device: cpu",
    ] {
        assert!(system.lines().any(|l| l == line), "{line}:\n{system}");
    }
    for key in ["os_version: ", "cpu_threads: ", "gpu_backend: "] {
        assert!(system.contains(key), "{key}:\n{system}");
    }
    let home_path = home.path().to_string_lossy();
    assert!(!system.contains(home_path.as_ref()), "{system}");
}

#[test]
fn system_txt_says_when_config_cannot_be_read() {
    let home = Home::new();
    let (config, data) = fixture(&home);
    fs::write(config.join("config.yaml"), "version: [깨진-값-5c3e\n").unwrap();
    let zip = home.path().join("out.zip");
    let out = home.talkloft(&[
        "diagnostics",
        "export",
        "--output",
        zip.to_str().unwrap(),
        "--config-dir",
        config.to_str().unwrap(),
        "--data-dir",
        data.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "stderr: {}", text(&out.stderr));
    let system = zip_text(&zip, "system.txt");
    assert!(
        system
            .lines()
            .any(|l| l == "config: 읽을 수 없음(해석 실패)"),
        "{system}"
    );
    assert!(!system.contains("stt."), "{system}");
    assert!(!system.contains("5c3e"), "설정 값을 싣지 않는다:\n{system}");
}

#[test]
fn export_writes_the_listed_entries() {
    let home = Home::new();
    let (config, data) = fixture(&home);
    let zip = home.path().join("out.zip");
    let out = home.talkloft(&[
        "diagnostics",
        "export",
        "--include-content-logs",
        "--output",
        zip.to_str().unwrap(),
        "--config-dir",
        config.to_str().unwrap(),
        "--data-dir",
        data.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "stderr: {}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("넣는 것:") && stdout.contains("만들었다:"),
        "{stdout}"
    );
    let names = zip_names(&zip);
    assert!(
        names.iter().any(|n| n.starts_with("logs/content-")),
        "{names:?}"
    );
    assert!(
        !names.iter().any(|n| n.contains("talkloft.db")),
        "{names:?}"
    );

    // 같은 경로로 다시 만들면 덮어쓰지 않고 실패한다(앱의 대화 상자 승인 경로와 달리 CLI 는 거부한다).
    let before = fs::read(&zip).unwrap();
    let again = home.talkloft(&[
        "diagnostics",
        "export",
        "--output",
        zip.to_str().unwrap(),
        "--config-dir",
        config.to_str().unwrap(),
        "--data-dir",
        data.to_str().unwrap(),
    ]);
    assert!(!again.status.success());
    assert_eq!(fs::read(&zip).unwrap(), before);
}

#[test]
fn verbose_logs_go_to_stderr_and_file_never_stdout() {
    let home = Home::new();
    let (config, data) = fixture(&home);
    // 기본 데이터 폴더가 있어야 CLI 가 로그를 건다.
    fs::create_dir_all(home.data_dir()).unwrap();
    let out = home.talkloft(&[
        "-v",
        "diagnostics",
        "export",
        "--json",
        "--output",
        "x.zip",
        "--config-dir",
        config.to_str().unwrap(),
        "--data-dir",
        data.to_str().unwrap(),
    ]);
    // 표준 출력은 JSON 하나 그대로다.
    let value = json(&out);
    assert!(value["output"].as_str().unwrap().ends_with("x.zip"));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("diagnostics exported"), "{stderr}");

    let logs: Vec<_> = fs::read_dir(home.data_dir().join("logs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(logs.len(), 1, "{logs:?}");
    let name = logs[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with("cli-") && name.ends_with(".log"), "{name}");
    assert!(
        fs::read_to_string(&logs[0])
            .unwrap()
            .contains("diagnostics exported")
    );
}

#[test]
fn without_a_data_folder_the_cli_writes_no_log() {
    let home = Home::new();
    let (config, data) = fixture(&home);
    let out = home.talkloft(&[
        "diagnostics",
        "export",
        "--dry-run",
        "--config-dir",
        config.to_str().unwrap(),
        "--data-dir",
        data.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "stderr: {}", text(&out.stderr));
    assert!(!home.data_dir().exists());
}
