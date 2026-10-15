use std::fs;
use std::io::Read;

use super::*;
use crate::readiness::HotkeyFailure;

/// 사용자 이름 대신 쓰는 표식. 경로가 `system.txt` 에 새면 이것이 보인다.
const USER: &str = "사용자-폴더-a91e";

fn facts() -> AppFacts {
    AppFacts {
        spec: DeviceSpec {
            os: "macos",
            arch: "aarch64",
            ram_bytes: Some(16 * 1024 * 1024 * 1024),
            nvidia_vram_bytes: None,
        },
        permissions: PermissionStatus {
            accessibility: PermissionState::Granted,
            microphone: PermissionState::NotDetermined,
        },
        hotkeys: HotkeyState::Running {
            failures: vec![HotkeyFailure {
                action: "cancel".into(),
                keys: "escape".into(),
                error: "이미 다른 앱이 쓴다".into(),
            }],
        },
    }
}

fn value<'a>(lines: &'a [(String, String)], key: &str) -> Option<&'a str> {
    lines
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

#[test]
fn app_lines_add_ram_gpu_permissions_and_hotkey_results() {
    let lines = app_lines(&facts());

    assert_eq!(value(&lines, "ram"), Some("17179869184 bytes (16.0 GiB)"));
    assert_eq!(value(&lines, "gpu_device"), Some("Apple Silicon 통합 GPU"));
    assert_eq!(value(&lines, "permission.accessibility"), Some("granted"));
    assert_eq!(
        value(&lines, "permission.microphone"),
        Some("not_determined")
    );
    assert_eq!(value(&lines, "hotkeys"), Some("일부 실패(1개)"));
    assert_eq!(
        value(&lines, "hotkey.cancel"),
        Some("실패 keys=escape error=이미 다른 앱이 쓴다")
    );

    let not_started = app_lines(&AppFacts {
        hotkeys: HotkeyState::NotStarted {
            detail: "접근성 권한이 없다".into(),
        },
        ..facts()
    });
    assert_eq!(
        value(&not_started, "hotkeys"),
        Some("시작 못 함: 접근성 권한이 없다")
    );
}

#[test]
fn gpu_device_on_windows_reads_nvidia_vram() {
    let spec = |vram| DeviceSpec {
        os: "windows",
        arch: "x86_64",
        ram_bytes: None,
        nvidia_vram_bytes: vram,
    };
    assert_eq!(gpu_device(&spec(Some(0))), "NVIDIA 없음");
    assert_eq!(
        gpu_device(&spec(Some(8 * 1024 * 1024 * 1024))),
        "NVIDIA VRAM 8589934592 bytes (8.0 GiB)"
    );
    assert_eq!(gpu_device(&spec(None)), "unknown");
}

struct Folders {
    _dir: tempfile::TempDir,
    paths: Paths,
    out_dir: std::path::PathBuf,
}

/// 설정 폴더(평문 키가 든 설정 하나)와 로그 폴더(일반·충돌·내용 로그)를 만든다.
fn folders() -> Folders {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(USER);
    let paths = Paths::new(root.join("config"), root.join("data"));
    fs::create_dir_all(&paths.config_dir).unwrap();
    fs::write(
        paths.config_dir.join("config.yaml"),
        "version: 1\nllm:\n  providers:\n    remote:\n      api_key: sk-ant-PLAIN-5d21\n",
    )
    .unwrap();
    let logs = paths.data_dir.join("logs");
    fs::create_dir_all(&logs).unwrap();
    fs::write(logs.join("app-20261014.log"), "INFO runtime started\n").unwrap();
    fs::write(logs.join("crash-20261013-101010.log"), "panic\n").unwrap();
    fs::write(logs.join("content-20261014.log"), "{\"text\":\"내용\"}\n").unwrap();
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    Folders {
        _dir: dir,
        paths,
        out_dir,
    }
}

fn today() -> Date {
    Date::constant(2026, 10, 14)
}

fn names(zip_path: &Path) -> Vec<String> {
    let mut archive = zip::ZipArchive::new(fs::File::open(zip_path).unwrap()).unwrap();
    (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().unwrap().into_owned())
        .collect()
}

fn read(zip_path: &Path, name: &str) -> String {
    let mut archive = zip::ZipArchive::new(fs::File::open(zip_path).unwrap()).unwrap();
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[test]
fn export_writes_app_lines_and_leaves_content_logs_out_by_default() {
    let f = folders();
    let system = app_lines(&facts());
    let out = f.out_dir.join("diag.zip");

    let exported = export(&input(&f.paths, system, false, today()), &out).unwrap();

    assert_eq!(exported.path, out.display().to_string());
    let names = names(&out);
    assert!(
        names.contains(&"logs/app-20261014.log".to_owned()),
        "{names:?}"
    );
    assert!(names.contains(&"logs/crash-20261013-101010.log".to_owned()));
    assert!(names.contains(&"config/config.yaml".to_owned()));
    assert!(
        !names.iter().any(|n| n.starts_with("logs/content-")),
        "{names:?}"
    );
    assert_eq!(exported.written as usize, names.len());

    let system = read(&out, "system.txt");
    assert!(
        system.contains("ram: 17179869184 bytes (16.0 GiB)\n"),
        "{system}"
    );
    assert!(system.contains("permission.accessibility: granted\n"));
    assert!(system.contains("hotkey.cancel: 실패 keys=escape"));
    assert!(!system.contains("a91e"), "{system}");
    // 설정 사본은 runtime 이 가린다(앱이 그 길을 거치는지만 본다).
    assert!(!read(&out, "config/config.yaml").contains("PLAIN-5d21"));
}

#[test]
fn content_logs_go_in_only_when_chosen() {
    let f = folders();
    let preview_off = preview(&input(&f.paths, Vec::new(), false, today())).unwrap();
    assert_eq!(preview_off.content_logs, 1);
    assert!(
        !preview_off
            .entries
            .iter()
            .any(|e| e.path.starts_with("logs/content-"))
    );
    assert!(
        preview_off
            .excluded
            .iter()
            .any(|e| e.contains("내용 디버그 로그"))
    );

    let out = f.out_dir.join("with-content.zip");
    export(&input(&f.paths, Vec::new(), true, today()), &out).unwrap();
    assert!(names(&out).contains(&"logs/content-20261014.log".to_owned()));
}

#[test]
fn export_does_not_overwrite_an_existing_file() {
    let f = folders();
    let out = f.out_dir.join("diag.zip");
    fs::write(&out, "사람이 둔 파일").unwrap();

    let result = export(&input(&f.paths, Vec::new(), false, today()), &out);

    assert_eq!(result, Err(ALREADY_EXISTS.to_owned()));
    assert_eq!(fs::read_to_string(&out).unwrap(), "사람이 둔 파일");
}

#[test]
fn file_name_and_extension() {
    let now = jiff::civil::date(2026, 10, 14)
        .at(15, 4, 5, 0)
        .to_zoned(jiff::tz::TimeZone::UTC)
        .unwrap();
    assert_eq!(
        default_file_name(&now),
        "talkloft-diagnostics-20261014-150405.zip"
    );
    assert_eq!(
        with_zip_extension("a/진단".into()),
        std::path::PathBuf::from("a/진단.zip")
    );
    assert_eq!(
        with_zip_extension("a/b.ZIP".into()),
        std::path::PathBuf::from("a/b.ZIP")
    );
}
