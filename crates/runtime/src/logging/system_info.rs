//! 진단 zip 의 `system.txt` (logging.md 「충돌 기록과 진단 정보 내보내기」).
//!
//! runtime 이 새 의존 없이 알 수 있는 것만 채운다: 실행 파일·버전, OS·OS 버전·아키텍처, CPU 스레드 수, 빌드된 GPU
//! 백엔드, STT 제공자의 `device`, 받은 카탈로그 모델과 검증된 sha256, 불러온 모델. RAM·GPU 장치·권한 상태·단축키
//! 등록 결과는 앱이 [`SystemInfo::collect`] 결과 뒤에 더한다.
//!
//! 경로는 넣지 않는다. 데이터 폴더·모델 파일 경로에는 사용자 이름(홈 폴더)이 들어 있다. 카탈로그 밖 모델
//! (`model_path`)도 경로 대신 「카탈로그 밖 파일」이라고만 쓴다.

use std::path::Path;

use talkloft_config::config_file::{Config, SttDevice, SttProviderType};
use talkloft_engine::catalog::Catalog;
use talkloft_engine::models::{LocalState, ModelStore};
use talkloft_engine::supervisor::EngineSupervisor;

/// [`SystemInfo::collect`] 의 입력. 모르는 것은 `None` 으로 두면 그 줄을 쓰지 않는다.
#[derive(Clone, Copy)]
pub struct SystemInfo<'a> {
    /// 실행 파일 이름(`talkloft-app`, `talkloft (CLI)`).
    pub executable: &'a str,
    pub version: &'a str,
    /// 받은 모델을 찾는 데이터 폴더(`models/` 의 부모).
    pub data_dir: &'a Path,
    /// 지금 `config.yaml`. 있으면 STT 제공자별 모델·`device` 를 쓴다.
    pub config: Option<&'a Config>,
    /// 실행 중인 엔진. 있으면 불러온 모델과 실제로 붙은 백엔드·장치를 쓴다. 워커를 새로 띄우지 않는다.
    pub engine: Option<&'a EngineSupervisor>,
}

impl SystemInfo<'_> {
    /// `system.txt` 의 `이름: 값` 줄. 순서대로 쓴다.
    pub fn collect(&self) -> Vec<(String, String)> {
        let mut out = vec![
            ("executable".to_owned(), self.executable.to_owned()),
            ("version".to_owned(), self.version.to_owned()),
            ("os".to_owned(), std::env::consts::OS.to_owned()),
            (
                "os_version".to_owned(),
                os_version().unwrap_or_else(|| "unknown".to_owned()),
            ),
            ("arch".to_owned(), std::env::consts::ARCH.to_owned()),
            (
                "cpu_threads".to_owned(),
                std::thread::available_parallelism()
                    .map_or_else(|_| "unknown".to_owned(), |n| n.to_string()),
            ),
            ("gpu_backend".to_owned(), BUILT_GPU_BACKEND.to_owned()),
        ];
        if let Some(config) = self.config {
            out.push(("stt.mode".to_owned(), config.stt.mode.as_str().to_owned()));
            out.push((
                "stt.remote".to_owned(),
                config
                    .stt
                    .remote
                    .clone()
                    .unwrap_or_else(|| "없음".to_owned()),
            ));
            for (name, provider) in &config.stt.providers {
                if provider.kind.is_remote() {
                    // 주소는 싣지 않는다(userinfo·키가 든 쿼리가 있을 수 있다). 기기 밖으로 나가는지만 적는다. 클라우드는
                    // 모델·주소를 생략하면 그 회사의 기본값이다(D-73).
                    let model = provider
                        .model
                        .as_deref()
                        .or(provider.kind.default_model())
                        .unwrap_or("없음");
                    let label = match provider.kind {
                        SttProviderType::OpenaiCompatible => "원격 서버".to_owned(),
                        kind => format!("클라우드 {}", kind.as_str()),
                    };
                    out.push((format!("stt.{name}.model"), format!("{model} ({label})")));
                    let leaves = provider
                        .base_url
                        .as_deref()
                        .or(provider.kind.default_base_url())
                        .is_some_and(|url| !talkloft_llm::is_loopback_url(url));
                    out.push((
                        format!("stt.{name}.address"),
                        if leaves {
                            "이 기기 밖"
                        } else {
                            "루프백"
                        }
                        .to_owned(),
                    ));
                    continue;
                }
                let model = match (&provider.model, &provider.model_path) {
                    (Some(model), _) => match &provider.quant {
                        Some(quant) => format!("{model} {quant}"),
                        None => model.clone(),
                    },
                    (None, Some(_)) => "카탈로그 밖 파일(sha256 검증 없음)".to_owned(),
                    (None, None) => "없음".to_owned(),
                };
                out.push((format!("stt.{name}.model"), model));
                out.push((
                    format!("stt.{name}.device"),
                    device_name(provider.device()).to_owned(),
                ));
            }
        }
        let store = ModelStore::new(self.data_dir);
        for model in &Catalog::builtin().models {
            for file in &model.files {
                let state = match store.local_state(model, file) {
                    LocalState::Missing => continue,
                    LocalState::Partial { bytes } => format!("받는 중({bytes} bytes)"),
                    LocalState::Present {
                        verified: true,
                        bytes,
                    } => match store.verified_sha256(model, file) {
                        Some(sha256) => format!("검증됨 sha256={sha256} ({bytes} bytes)"),
                        None => format!("검증 기록 없음({bytes} bytes)"),
                    },
                    LocalState::Present {
                        verified: false,
                        bytes,
                    } => format!("검증 기록 없음({bytes} bytes)"),
                };
                out.push((format!("model.{}.{}", model.id, file.quant), state));
            }
        }
        if let Some(engine) = self.engine {
            let loaded = engine.loaded().map_or_else(
                || "없음".to_owned(),
                |info| {
                    format!(
                        "{} {} backend={} device={} gpu={}",
                        info.arch, info.variant, info.backend, info.device, info.on_gpu
                    )
                },
            );
            out.push(("engine.loaded".to_owned(), loaded));
        }
        out
    }
}

/// engine 이 켜는 GPU 백엔드(workspace.md 「공통 규칙」, engine `Cargo.toml` 의 대상별 기능).
const BUILT_GPU_BACKEND: &str = if cfg!(target_os = "macos") {
    "metal"
} else if cfg!(all(windows, target_arch = "x86_64")) {
    "vulkan"
} else {
    "없음(CPU 만)"
};

fn device_name(device: SttDevice) -> &'static str {
    match device {
        SttDevice::Auto => "auto",
        SttDevice::Gpu => "gpu",
        SttDevice::Cpu => "cpu",
    }
}

/// macOS 는 시스템 버전 파일을 읽는다(프로세스를 띄우지 않는다).
#[cfg(target_os = "macos")]
fn os_version() -> Option<String> {
    let plist = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok()?;
    let value = |key: &str| {
        let pattern = format!(r"<key>{key}</key>\s*<string>([^<]+)</string>");
        regex::Regex::new(&pattern)
            .ok()?
            .captures(&plist)
            .map(|c| c[1].trim().to_owned())
    };
    let version = value("ProductVersion")?;
    Some(match value("ProductBuildVersion") {
        Some(build) => format!("{version} ({build})"),
        None => version,
    })
}

/// Windows 는 `ver` 의 출력(`Microsoft Windows [Version 10.0.26100.1234]`)을 쓴다. 콘솔 창을 띄우지 않는다.
#[cfg(windows)]
fn os_version() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = std::process::Command::new("cmd")
        .args(["/C", "ver"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn os_version() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn value<'a>(entries: &'a [(String, String)], key: &str) -> Option<&'a str> {
        entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn lists_system_settings_and_downloaded_models_without_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path().join("사용자-폴더-3f9a");
        // 성긴 파일이라도 작은 것이 낫다(Windows CI). 가장 작은 파일을 검증된 것으로, 다음 것을 받는 중으로 둔다.
        let mut files: Vec<_> = Catalog::builtin()
            .models
            .iter()
            .flat_map(|m| m.files.iter().map(move |f| (m, f)))
            .collect();
        files.sort_by_key(|(_, f)| f.size_bytes);
        let (verified, verified_file) = files[0];
        let (partial, partial_file) = files[1];
        let store = ModelStore::new(&data_dir);

        // 검증된 파일: 크기만 맞춘 성긴 파일과 검증 기록(해시는 다시 계산하지 않는다).
        let path = store.file_path(verified, verified_file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(&path)
            .unwrap()
            .set_len(verified_file.size_bytes)
            .unwrap();
        let record = serde_json::json!({
            "sha256": verified_file.sha256,
            "size_bytes": verified_file.size_bytes,
        });
        let mut record_path = path.into_os_string();
        record_path.push(".verified");
        fs::write(record_path, record.to_string()).unwrap();
        // 받다 만 파일.
        let part = store.file_path(partial, partial_file);
        fs::create_dir_all(part.parent().unwrap()).unwrap();
        let mut part = part.into_os_string();
        part.push(".part");
        fs::write(part, b"abc").unwrap();

        let config: Config = serde_json::from_value(serde_json::json!({
            "stt": {
                "default": "local",
                "providers": {
                    "local": { "type": "transcribe_cpp", "model": "whisper-small", "quant": "Q8_0", "device": "gpu" },
                    "mine": { "type": "transcribe_cpp", "model_path": data_dir.join("custom.gguf") },
                    "remote": { "type": "openai_compatible", "base_url": "http://user:pw-3f9a@gpu-box.local:8080/v1", "model": "whisper-large-v3-turbo" },
                    "here": { "type": "openai_compatible", "base_url": "http://127.0.0.1:18178/v1", "model": "m" },
                    "dg": { "type": "deepgram", "api_key": "keychain:dg" },
                    "el": { "type": "elevenlabs", "api_key": "keychain:el", "model": "scribe_v3", "base_url": "http://localhost:9/v1" },
                },
                "mode": "remote_first",
                "remote": "remote",
            },
        }))
        .unwrap();
        let entries = SystemInfo {
            executable: "talkloft (CLI)",
            version: "9.9.9",
            data_dir: &data_dir,
            config: Some(&config),
            engine: None,
        }
        .collect();

        assert_eq!(value(&entries, "executable"), Some("talkloft (CLI)"));
        assert_eq!(value(&entries, "version"), Some("9.9.9"));
        assert_eq!(value(&entries, "os"), Some(std::env::consts::OS));
        assert!(value(&entries, "os_version").is_some());
        assert!(value(&entries, "cpu_threads").is_some_and(|v| v.parse::<usize>().is_ok()));
        assert_eq!(value(&entries, "gpu_backend"), Some(BUILT_GPU_BACKEND));
        assert_eq!(
            value(&entries, "stt.local.model"),
            Some("whisper-small Q8_0")
        );
        assert_eq!(value(&entries, "stt.local.device"), Some("gpu"));
        assert_eq!(value(&entries, "stt.mine.device"), Some("auto"));
        // 원격 STT(D-55): 방식과 제공자 ID, 모델, 기기 밖으로 나가는지만. 주소는 싣지 않는다.
        assert_eq!(value(&entries, "stt.mode"), Some("remote_first"));
        assert_eq!(value(&entries, "stt.remote"), Some("remote"));
        assert_eq!(
            value(&entries, "stt.remote.model"),
            Some("whisper-large-v3-turbo (원격 서버)")
        );
        assert_eq!(value(&entries, "stt.remote.address"), Some("이 기기 밖"));
        assert_eq!(value(&entries, "stt.here.address"), Some("루프백"));
        assert_eq!(value(&entries, "stt.remote.device"), None);
        // 클라우드(D-73): 생략한 모델·주소는 그 회사의 기본값이다.
        assert_eq!(
            value(&entries, "stt.dg.model"),
            Some("nova-3 (클라우드 deepgram)")
        );
        assert_eq!(value(&entries, "stt.dg.address"), Some("이 기기 밖"));
        assert_eq!(value(&entries, "stt.dg.device"), None);
        assert_eq!(
            value(&entries, "stt.el.model"),
            Some("scribe_v3 (클라우드 elevenlabs)")
        );
        assert_eq!(value(&entries, "stt.el.address"), Some("루프백"));
        for (key, value) in &entries {
            assert!(!value.contains("gpu-box"), "{key}: {value}");
        }
        let model_key = format!("model.{}.{}", verified.id, verified_file.quant);
        assert!(
            value(&entries, &model_key).is_some_and(|v| v.contains(&format!(
                "sha256={}",
                verified_file.sha256.to_ascii_lowercase()
            ))),
            "{entries:?}"
        );
        let partial_key = format!("model.{}.{}", partial.id, partial_file.quant);
        assert_eq!(value(&entries, &partial_key), Some("받는 중(3 bytes)"));
        // 받지 않은 모델은 쓰지 않는다.
        assert_eq!(
            entries
                .iter()
                .filter(|(k, _)| k.starts_with("model."))
                .count(),
            2,
            "{entries:?}"
        );
        // 경로(사용자 이름이 든 데이터 폴더)는 어느 값에도 없다.
        for (key, value) in &entries {
            assert!(!value.contains("3f9a"), "{key}: {value}");
            assert!(!value.contains("custom.gguf"), "{key}: {value}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reads_macos_version_from_the_system_file() {
        let version = os_version().expect("SystemVersion.plist");
        assert!(
            version.split('.').next().unwrap().parse::<u32>().is_ok(),
            "{version}"
        );
    }
}
