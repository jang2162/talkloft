//! 첫 실행 안내 4단계(onboarding.md 「STT 모델 추천」): 받을 모델과 크기·남은 디스크 공간, 기기 사양, 받기와 진행률.
//!
//! 받는 모델은 `stt.default` 제공자가 가리키는 카탈로그 모델이다 — 앱이 실제로 올리는 것이 그것이다. 사양이
//! 낮으면 저사양 모델(카탈로그 `recommended: low_spec`)을 함께 보인다. 그것을 고르면 안내가 먼저 그 제공자의 `model` 을
//! 쓰기 경로로 저장하고(`onboarding::picks`) 받는다.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use serde::Serialize;
use specta::Type;
use talkloft_config::ConfigSet;
use talkloft_engine::catalog::{Catalog, CatalogModel, ModelFile, Recommended};
use talkloft_engine::models::{DownloadEvent, DownloadOptions, LocalState, ModelError, ModelStore};

const GIB: u64 = 1024 * 1024 * 1024;
/// D-03 권장 사양(mvp.md 「하드웨어 기준」): Apple Silicon 16GB 이상, 또는 VRAM 8GB 이상 NVIDIA GPU.
const MAC_MIN_RAM: u64 = 16 * GIB;
const NVIDIA_MIN_VRAM: u64 = 8 * GIB;

/// 기기 사양 확인에 쓰는 값. 모르는 값은 `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSpec {
    pub os: &'static str,
    pub arch: &'static str,
    pub ram_bytes: Option<u64>,
    /// Windows: 가장 큰 NVIDIA 어댑터의 전용 VRAM. NVIDIA 가 없으면 `Some(0)`, 읽지 못했으면 `None`.
    pub nvidia_vram_bytes: Option<u64>,
}

/// 권장 사양 이상인가. 판단할 값이 없으면 `None`(화면은 사양 안내를 띄우지 않는다).
pub fn meets_recommended_spec(spec: &DeviceSpec) -> Option<bool> {
    match spec.os {
        "macos" if spec.arch != "aarch64" => Some(false),
        "macos" => spec.ram_bytes.map(|ram| ram >= MAC_MIN_RAM),
        "windows" => spec.nvidia_vram_bytes.map(|vram| vram >= NVIDIA_MIN_VRAM),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct ModelStatus {
    /// `stt.default`.
    pub provider: String,
    /// 받을 카탈로그 모델. `model_path`(카탈로그 밖 파일)면 `None`.
    pub model: Option<ModelChoice>,
    pub file: ModelFileState,
    /// 권장 사양 미만이면 `false`. 모르면 `None`.
    pub meets_spec: Option<bool>,
    /// 사양이 낮을 때 보일 저사양 모델.
    pub low_spec_alternative: Option<ModelChoice>,
    pub disk_free_bytes: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct ModelChoice {
    pub id: String,
    pub name: String,
    pub quant: String,
    pub size_bytes: f64,
    pub license: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ModelFileState {
    Missing,
    Partial {
        bytes: f64,
    },
    /// 받았고 검증 기록이 카탈로그와 맞는다.
    Ready,
    /// 파일은 있는데 검증 기록이 없다. 받기를 다시 누르면 검증부터 한다.
    Unverified,
    /// `model_path` 로 지정한 카탈로그 밖 파일.
    External {
        exists: bool,
    },
    /// 설정이 가리키는 것을 찾지 못했다(제공자·모델·양자화 이름).
    Invalid {
        detail: String,
    },
}

/// 사양이 낮을 때 권하는 카탈로그 모델(`recommended: low_spec`, whisper-small).
pub fn low_spec_model() -> Option<&'static CatalogModel> {
    Catalog::builtin()
        .models
        .iter()
        .find(|m| m.recommended == Some(Recommended::LowSpec))
}

pub fn status(
    models: &ModelStore,
    config: &ConfigSet,
    spec: Option<bool>,
    disk_free_bytes: Option<u64>,
) -> ModelStatus {
    let provider = config.config.stt.default.clone();
    let low_spec_alternative = low_spec_model().and_then(|m| m.file(None).map(|f| choice(m, f)));
    let base = ModelStatus {
        provider: provider.clone(),
        model: None,
        file: ModelFileState::Missing,
        meets_spec: spec,
        low_spec_alternative,
        disk_free_bytes: disk_free_bytes.map(|b| b as f64),
    };
    let Some(target) = config.config.stt.providers.get(&provider) else {
        return ModelStatus {
            file: ModelFileState::Invalid {
                detail: format!("`stt.providers` 에 `{provider}` 가 없다"),
            },
            ..base
        };
    };
    if let Some(path) = &target.model_path {
        return ModelStatus {
            file: ModelFileState::External {
                exists: std::path::Path::new(path).is_file(),
            },
            ..base
        };
    }
    match catalog_target(target.model.as_deref(), target.quant.as_deref()) {
        Ok((model, file)) => ModelStatus {
            model: Some(choice(model, file)),
            file: match models.local_state(model, file) {
                LocalState::Missing => ModelFileState::Missing,
                LocalState::Partial { bytes } => ModelFileState::Partial {
                    bytes: bytes as f64,
                },
                LocalState::Present { verified: true, .. } => ModelFileState::Ready,
                LocalState::Present {
                    verified: false, ..
                } => ModelFileState::Unverified,
            },
            ..base
        },
        Err(detail) => ModelStatus {
            file: ModelFileState::Invalid { detail },
            ..base
        },
    }
}

/// 설정의 모델 ID·양자화로 카탈로그 파일을 찾는다. 대소문자는 가리지 않는다(runtime `stt::model_spec` 과 같다).
pub fn catalog_target(
    model: Option<&str>,
    quant: Option<&str>,
) -> Result<(&'static CatalogModel, &'static ModelFile), String> {
    let id = model.ok_or("제공자에 `model` 이 없다")?;
    let model = Catalog::builtin()
        .models
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(id))
        .ok_or_else(|| format!("모델 `{id}` 은 카탈로그에 없다"))?;
    let file = match quant {
        Some(quant) => model
            .files
            .iter()
            .find(|f| f.quant.eq_ignore_ascii_case(quant)),
        None => model.file(None),
    }
    .ok_or_else(|| {
        format!(
            "모델 `{}` 에 양자화 `{}` 가 없다",
            model.id,
            quant.unwrap_or("-")
        )
    })?;
    Ok((model, file))
}

fn choice(model: &CatalogModel, file: &ModelFile) -> ModelChoice {
    ModelChoice {
        id: model.id.clone(),
        name: model.name.clone(),
        quant: file.quant.clone(),
        size_bytes: file.size_bytes as f64,
        license: model.license.clone(),
    }
}

/// 화면으로 보내는 받기 진행(`model-download` 이벤트의 값).
#[derive(Clone, Debug, PartialEq, Serialize, Type, tauri_specta::Event)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum ModelDownload {
    Progress { downloaded: f64, total: f64 },
    Retrying { attempt: u32 },
    Verifying,
    Finished,
    Cancelled,
    Failed { detail: String },
}

/// 진행 중인 받기 하나. 버려도 받기는 끝까지 간다 — 멈추려면 [`DownloadJob::cancel`].
pub struct DownloadJob {
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DownloadJob {
    /// 블로킹 받기를 스레드에서 돌린다. `on_event` 는 그 스레드에서 불린다.
    pub fn start(
        models: ModelStore,
        model: &'static CatalogModel,
        file: &'static ModelFile,
        mirrors: Vec<String>,
        on_event: impl Fn(ModelDownload) + Send + 'static,
    ) -> std::io::Result<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let options = DownloadOptions {
            mirrors,
            cancel: Some(Arc::clone(&cancel)),
            ..DownloadOptions::default()
        };
        let thread = std::thread::Builder::new()
            .name("talkloft-model-download".into())
            .spawn(move || {
                let mut last_percent = None;
                let result = models.download(model, file, &options, &mut |event| match event {
                    DownloadEvent::Progress { downloaded, total } => {
                        // 1% 단위로만 보낸다. 바이트마다 화면을 깨우지 않는다.
                        let percent = downloaded.saturating_mul(100).checked_div(total);
                        if percent != last_percent {
                            last_percent = percent;
                            on_event(ModelDownload::Progress {
                                downloaded: downloaded as f64,
                                total: total as f64,
                            });
                        }
                    }
                    DownloadEvent::Retrying { attempt, .. } => {
                        on_event(ModelDownload::Retrying { attempt })
                    }
                    DownloadEvent::Verifying => on_event(ModelDownload::Verifying),
                    DownloadEvent::Started { .. } | DownloadEvent::Redownloading { .. } => {}
                });
                on_event(match result {
                    Ok(_) => ModelDownload::Finished,
                    Err(ModelError::Cancelled) => ModelDownload::Cancelled,
                    Err(error) => {
                        tracing::warn!(model = %model.id, %error, "model download failed");
                        ModelDownload::Failed {
                            detail: error.to_string(),
                        }
                    }
                });
            })?;
        Ok(Self {
            cancel,
            thread: Some(thread),
        })
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

/// 이 기기의 사양. 읽지 못한 값은 `None`.
pub fn device_spec() -> DeviceSpec {
    DeviceSpec {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        ram_bytes: ram_bytes(),
        nvidia_vram_bytes: nvidia_vram_bytes(),
    }
}

#[cfg(target_os = "macos")]
fn ram_bytes() -> Option<u64> {
    let mut size: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    // SAFETY: `hw.memsize` 는 u64 하나를 쓴다. 버퍼와 길이를 그 크기로 넘긴다.
    let rc = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&mut size as *mut u64).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (rc == 0).then_some(size)
}

#[cfg(windows)]
fn ram_bytes() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `dwLength` 를 채운 구조체 하나를 넘긴다.
    unsafe { GlobalMemoryStatusEx(&mut status) }
        .ok()
        .map(|()| status.ullTotalPhys)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn ram_bytes() -> Option<u64> {
    None
}

#[cfg(windows)]
fn nvidia_vram_bytes() -> Option<u64> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    const NVIDIA: u32 = 0x10DE;
    // SAFETY: DXGI 팩토리를 만들고 어댑터 설명만 읽는다. 장치를 만들지 않는다.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut best = 0u64;
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            if let Ok(desc) = adapter.GetDesc1()
                && desc.VendorId == NVIDIA
            {
                best = best.max(desc.DedicatedVideoMemory as u64);
            }
            i += 1;
        }
        Some(best)
    }
}

#[cfg(not(windows))]
fn nvidia_vram_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use std::fs;

    use talkloft_config::Platform;

    use super::*;

    fn spec(
        os: &'static str,
        arch: &'static str,
        ram: Option<u64>,
        vram: Option<u64>,
    ) -> DeviceSpec {
        DeviceSpec {
            os,
            arch,
            ram_bytes: ram,
            nvidia_vram_bytes: vram,
        }
    }

    #[test]
    fn spec_follows_the_d03_thresholds() {
        assert_eq!(
            meets_recommended_spec(&spec("macos", "aarch64", Some(16 * GIB), None)),
            Some(true)
        );
        assert_eq!(
            meets_recommended_spec(&spec("macos", "aarch64", Some(8 * GIB), None)),
            Some(false)
        );
        assert_eq!(
            meets_recommended_spec(&spec("macos", "x86_64", Some(64 * GIB), None)),
            Some(false)
        );
        assert_eq!(
            meets_recommended_spec(&spec("macos", "aarch64", None, None)),
            None
        );
        assert_eq!(
            meets_recommended_spec(&spec("windows", "x86_64", Some(64 * GIB), Some(8 * GIB))),
            Some(true)
        );
        assert_eq!(
            meets_recommended_spec(&spec("windows", "x86_64", Some(64 * GIB), Some(6 * GIB))),
            Some(false)
        );
        // NVIDIA 가 없다.
        assert_eq!(
            meets_recommended_spec(&spec("windows", "x86_64", Some(64 * GIB), Some(0))),
            Some(false)
        );
        assert_eq!(
            meets_recommended_spec(&spec("windows", "x86_64", None, None)),
            None
        );
    }

    /// 그 OS 처음 값으로 읽은 설정(새 설정 DB와 같다). `dir` 은 받은 모델을 찾는 데이터 폴더라 설정과 상관없다.
    fn config(_dir: &std::path::Path) -> std::sync::Arc<ConfigSet> {
        let platform = Platform::MacOs;
        std::sync::Arc::new(
            talkloft_config::settings::initial_settings(platform)
                .to_config_set(platform)
                .unwrap()
                .value,
        )
    }

    #[test]
    fn default_config_targets_the_default_provider_model() {
        let dir = tempfile::tempdir().unwrap();
        let models = ModelStore::new(dir.path());
        let status = status(&models, &config(dir.path()), Some(false), Some(10 * GIB));
        assert_eq!(status.provider, "local");
        let model = status.model.unwrap();
        // config.md 기본 파일: `local` 은 whisper-large-v3-turbo q8_0.
        assert_eq!(model.id, "whisper-large-v3-turbo");
        assert_eq!(model.quant, "Q8_0");
        assert!(model.size_bytes > 0.0);
        assert_eq!(status.file, ModelFileState::Missing);
        assert_eq!(status.low_spec_alternative.unwrap().id, "whisper-small");
        assert_eq!(status.disk_free_bytes, Some((10 * GIB) as f64));
    }

    #[test]
    fn partial_and_unverified_files_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let models = ModelStore::new(dir.path());
        let (model, file) = catalog_target(Some("whisper-large-v3-turbo"), Some("q8_0")).unwrap();
        let path = models.file_path(model, file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path.with_file_name(format!("{}.part", file.filename)),
            b"abc",
        )
        .unwrap();
        let config = config(dir.path());
        assert_eq!(
            status(&models, &config, None, None).file,
            ModelFileState::Partial { bytes: 3.0 }
        );
        fs::write(&path, b"not verified").unwrap();
        assert_eq!(
            status(&models, &config, None, None).file,
            ModelFileState::Unverified
        );
    }

    #[test]
    fn unknown_catalog_names_are_invalid() {
        assert!(catalog_target(Some("no-such"), None).is_err());
        assert!(catalog_target(Some("whisper-small"), Some("q2_x")).is_err());
        assert!(catalog_target(None, None).is_err());
        assert!(catalog_target(Some("WHISPER-SMALL"), None).is_ok());
    }
}
