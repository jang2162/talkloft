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

/// 대화 상자가 `.zip` 경로를 돌려준 경우.
fn chosen(path: &Path) -> SaveTarget {
    SaveTarget::from_dialog(path.to_owned())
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

    let exported = export(&input(&f.paths, system, false, today()), &chosen(&out)).unwrap();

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
    export(&input(&f.paths, Vec::new(), true, today()), &chosen(&out)).unwrap();
    assert!(names(&out).contains(&"logs/content-20261014.log".to_owned()));
}

#[test]
fn export_replaces_the_file_the_user_chose_in_the_dialog() {
    let f = folders();
    let out = f.out_dir.join("diag.zip");
    fs::write(&out, "사람이 둔 파일").unwrap();

    export(&input(&f.paths, Vec::new(), false, today()), &chosen(&out)).unwrap();

    assert!(names(&out).contains(&"system.txt".to_owned()));
    assert_ne!(fs::read(&out).unwrap(), "사람이 둔 파일".as_bytes());
}

/// 대화 상자의 「바꾸기」 확인은 `.zip` 을 붙이기 전 이름에 대한 것이다. 붙인 이름의 파일은 승인 없이 바꾸지 않는다.
#[test]
fn export_does_not_overwrite_the_zip_name_the_dialog_never_asked_about() {
    let f = folders();
    let out = f.out_dir.join("diag.zip");
    fs::write(&out, "사람이 둔 파일").unwrap();

    let result = export(
        &input(&f.paths, Vec::new(), false, today()),
        &SaveTarget::from_dialog(f.out_dir.join("diag")),
    );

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
        SaveTarget::from_dialog("a/진단".into()),
        SaveTarget {
            path: "a/진단.zip".into(),
            replace_approved: false,
        }
    );
    assert_eq!(
        SaveTarget::from_dialog("a/b.ZIP".into()),
        SaveTarget {
            path: "a/b.ZIP".into(),
            replace_approved: true,
        }
    );
}

/// 실제 `Runtime` 으로 만든 `system.txt` 에 사용자 이름이 든 경로(데이터 폴더, `model_path`, 받는 중인 모델 파일)가
/// 없다. 경로가 섞일 수 있는 곳은 runtime 의 `SystemInfo` 라, 앱이 그것을 거쳐 만드는 줄 전체를 본다.
#[test]
fn system_txt_from_the_runtime_has_no_user_paths() {
    use std::ffi::OsString;
    use std::sync::Arc;

    use talkloft_config::{FileKind, Platform};
    use talkloft_engine::catalog::Catalog;
    use talkloft_engine::models::ModelStore;
    use talkloft_engine::supervisor::SupervisorOptions;
    use talkloft_runtime::secrets::MemorySecretStore;
    use talkloft_runtime::{RuntimeOptions, Secrets};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(USER);
    let paths = Paths::new(root.join("config"), root.join("data"));
    let options = || RuntimeOptions {
        paths: paths.clone(),
        platform: Platform::MacOs,
        secrets: Secrets::new(
            Arc::new(MemorySecretStore::new()),
            |_: &str| None::<OsString>,
        ),
        resource_dir: None,
        engine: SupervisorOptions::default(),
    };
    // 기본 설정을 만든 뒤 카탈로그 밖 모델(`model_path`)을 사용자 폴더 안에 둔 제공자를 더한다.
    drop(Runtime::start(options()).unwrap());
    let config_path = paths.config_dir.join(FileKind::Config.file_name());
    let text = fs::read_to_string(&config_path).unwrap();
    let model_path = root.join("models/mine.gguf");
    let text = text.replacen(
        "  providers:\n",
        &format!(
            "  providers:\n    mine:\n      type: transcribe_cpp\n      model_path: \"{}\"\n",
            model_path.display().to_string().replace('\\', "/")
        ),
        1,
    );
    fs::write(&config_path, text).unwrap();
    // 받다 만 카탈로그 모델 하나(모델 파일 경로가 줄에 새지 않는지).
    let model = &Catalog::builtin().models[0];
    let file = &model.files[0];
    let part = ModelStore::new(&paths.data_dir).file_path(model, file);
    fs::create_dir_all(part.parent().unwrap()).unwrap();
    let mut part = part.into_os_string();
    part.push(".part");
    fs::write(part, b"abc").unwrap();
    let (runtime, _) = Runtime::start(options()).unwrap();

    let lines = system_lines(&runtime, &facts());

    assert!(
        lines.iter().any(|(k, _)| k == "stt.mine.model"),
        "카탈로그 밖 제공자 줄이 있어야 시험이 경로를 본다: {lines:?}"
    );
    assert!(
        lines.iter().any(|(k, _)| k.starts_with("model.")),
        "{lines:?}"
    );
    assert!(lines.iter().any(|(k, _)| k == "ram"), "{lines:?}");
    let out = root.join("out.zip");
    export(&input(&paths, lines, false, today()), &chosen(&out)).unwrap();
    let system = read(&out, "system.txt");
    assert!(!system.contains("a91e"), "{system}");
    assert!(!system.contains("mine.gguf"), "{system}");
}
