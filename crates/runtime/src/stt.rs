//! 설정의 STT 제공자(`stt.providers.<이름>`)로 `TranscribeCppStt` 를 올린다(providers.md 「STT 제공자」,
//! models.md).
//!
//! 올리기는 엔진 워커를 띄우고 모델을 읽고 준비 운전까지 해 수 초가 걸린다. 그래서 [`crate::Runtime`]
//! 을 만들 때 하지 않고 부르는 쪽이 정한 때에 한다 — 앱은 시작 뒤 기본 제공자를, 첫 실행 안내는 모델을
//! 받은 뒤에 올린다.

use std::path::PathBuf;

use talkloft_config::ConfigSet;
use talkloft_config::config_file::{SttDevice, SttProviderConfig};
use talkloft_engine::catalog::{Catalog, CatalogModel};
use talkloft_engine::models::{ModelError, ModelStore};
use talkloft_engine::supervisor::{EngineError, EngineSupervisor};
use talkloft_engine::{ModelSpec, TranscribeCppStt};
use transcribe_cpp::Backend;

#[derive(Debug, thiserror::Error)]
pub enum SttError {
    #[error("`stt.providers` 에 `{0}` 가 없다")]
    UnknownProvider(String),
    #[error("STT 제공자 `{provider}`: `model` 이나 `model_path` 중 하나가 있어야 한다")]
    NoModel { provider: String },
    #[error(
        "STT 제공자 `{provider}`: 모델 `{model}` 은 카탈로그에 없다 — 카탈로그 밖 모델은 `model_path` 로 지정한다"
    )]
    UnknownModel { provider: String, model: String },
    #[error(
        "STT 제공자 `{provider}`: 모델 `{model}` ({quant}) 을 아직 받지 않았다 — `talkloft models download {model} --quant {quant}` 나 설정 창에서 받는다"
    )]
    NotDownloaded {
        provider: String,
        model: String,
        quant: String,
    },
    #[error("STT 제공자 `{provider}`: {}: 모델 파일이 없다", path.display())]
    MissingModelFile { provider: String, path: PathBuf },
    /// 양자화가 카탈로그에 없음, 검증 기록 없음, 크기가 다름.
    #[error("STT 제공자 `{provider}`: {source}")]
    Model {
        provider: String,
        source: ModelError,
    },
    #[error("STT 제공자 `{provider}`: 모델을 올리지 못했다: {source}")]
    Engine {
        provider: String,
        source: EngineError,
    },
}

/// 설정 하나로 올릴 파일을 정한다. 파일을 읽거나 워커를 띄우지 않는다.
///
/// 카탈로그 모델 ID 와 양자화는 대소문자를 가리지 않는다. 설정 예시(config.md)는 `qwen3-asr-1.7b`·
/// `q8_0` 로 쓰고 카탈로그는 `Qwen3-ASR-1.7B`·`Q8_0` 이라, 그대로 비교하면 설계 예시가 동작하지 않는다.
pub fn model_spec(
    models: &ModelStore,
    provider_name: &str,
    provider: &SttProviderConfig,
) -> Result<ModelSpec, SttError> {
    if let Some(path) = &provider.model_path {
        let path = PathBuf::from(path);
        if !path.is_file() {
            return Err(SttError::MissingModelFile {
                provider: provider_name.to_owned(),
                path,
            });
        }
        return Ok(ModelSpec::from_path(provider_name, path));
    }
    let Some(model_id) = &provider.model else {
        return Err(SttError::NoModel {
            provider: provider_name.to_owned(),
        });
    };
    let model = find_model(Catalog::builtin(), model_id).ok_or_else(|| SttError::UnknownModel {
        provider: provider_name.to_owned(),
        model: model_id.clone(),
    })?;
    let quant = match &provider.quant {
        Some(quant) => model
            .quants()
            .find(|q| q.eq_ignore_ascii_case(quant))
            .unwrap_or(quant.as_str()),
        None => model.default_quant.as_str(),
    };
    ModelSpec::from_catalog(models, model, Some(quant)).map_err(|source| match source {
        ModelError::Io(error) if error.kind() == std::io::ErrorKind::NotFound => {
            SttError::NotDownloaded {
                provider: provider_name.to_owned(),
                model: model.id.clone(),
                quant: quant.to_owned(),
            }
        }
        source => SttError::Model {
            provider: provider_name.to_owned(),
            source,
        },
    })
}

/// `stt.providers.<provider_name>` 을 올리고 준비 운전까지 한다. 블로킹이다(async 에서는
/// `spawn_blocking` 으로 부른다). 제공자 `id` 는 설정의 이름이다.
pub fn load_stt(
    engine: &EngineSupervisor,
    models: &ModelStore,
    config: &ConfigSet,
    provider_name: &str,
) -> Result<TranscribeCppStt, SttError> {
    let provider = config
        .config
        .stt
        .providers
        .get(provider_name)
        .ok_or_else(|| SttError::UnknownProvider(provider_name.to_owned()))?;
    let spec = model_spec(models, provider_name, provider)?;
    TranscribeCppStt::load_with(engine.clone(), spec, backend(provider.device))
        .map(|stt| stt.with_id(provider_name))
        .map_err(|source| SttError::Engine {
            provider: provider_name.to_owned(),
            source,
        })
}

/// 설정의 `device`. `gpu` 는 그 OS 의 GPU 백엔드(macOS Metal, Windows Vulkan)를 요구한다 — engine 이
/// 켜는 백엔드와 같다(workspace.md 「공통 규칙」). 다른 OS 에는 GPU 백엔드가 없어 `auto` 와 같다.
pub fn backend(device: SttDevice) -> Backend {
    match device {
        SttDevice::Auto => Backend::Auto,
        SttDevice::Cpu => Backend::Cpu,
        SttDevice::Gpu if cfg!(target_os = "macos") => Backend::Metal,
        SttDevice::Gpu if cfg!(windows) => Backend::Vulkan,
        SttDevice::Gpu => Backend::Auto,
    }
}

fn find_model<'a>(catalog: &'a Catalog, id: &str) -> Option<&'a CatalogModel> {
    catalog
        .models
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(id))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use talkloft_config::config_file::SttProviderType;
    use talkloft_engine::catalog::Recommended;

    use super::*;

    fn provider(model: Option<&str>, quant: Option<&str>) -> SttProviderConfig {
        SttProviderConfig {
            kind: SttProviderType::TranscribeCpp,
            model: model.map(str::to_owned),
            model_path: None,
            quant: quant.map(str::to_owned),
            device: SttDevice::Auto,
            timeout_ms: None,
        }
    }

    #[test]
    fn catalog_model_that_is_not_downloaded_is_a_clear_error() {
        let dir = tempfile::tempdir().unwrap();
        let models = ModelStore::new(dir.path());

        let error = model_spec(
            &models,
            "local",
            &provider(Some("qwen3-asr-1.7b"), Some("q8_0")),
        )
        .unwrap_err();

        match &error {
            SttError::NotDownloaded {
                provider,
                model,
                quant,
            } => {
                assert_eq!(provider, "local");
                assert_eq!(model, "Qwen3-ASR-1.7B");
                assert_eq!(quant, "Q8_0");
            }
            other => panic!("expected NotDownloaded, got {other:?}"),
        }
        assert!(error.to_string().contains("talkloft models download"));
    }

    #[test]
    fn unknown_catalog_model_and_quant_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let models = ModelStore::new(dir.path());

        assert!(matches!(
            model_spec(&models, "x", &provider(Some("no-such-model"), None)),
            Err(SttError::UnknownModel { .. })
        ));
        assert!(matches!(
            model_spec(&models, "x", &provider(Some("whisper-small"), Some("q2_x"))),
            Err(SttError::Model {
                source: ModelError::UnknownQuant { .. },
                ..
            })
        ));
        assert!(matches!(
            model_spec(&models, "x", &provider(None, None)),
            Err(SttError::NoModel { .. })
        ));
    }

    #[test]
    fn downloaded_file_without_a_verification_record_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let models = ModelStore::new(dir.path());
        let model = Catalog::builtin().model("whisper-small").unwrap();
        let file = model.file(None).unwrap();
        let path = models.file_path(model, file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(&path)
            .unwrap()
            .set_len(file.size_bytes)
            .unwrap();

        let error =
            model_spec(&models, "local", &provider(Some("whisper-small"), None)).unwrap_err();

        assert!(
            matches!(
                error,
                SttError::Model {
                    source: ModelError::Unverified { .. },
                    ..
                }
            ),
            "{error:?}"
        );
    }

    #[test]
    fn model_path_must_exist_and_is_used_as_is() {
        let dir = tempfile::tempdir().unwrap();
        let models = ModelStore::new(dir.path());
        let missing = dir.path().join("mine.gguf");
        let mut config = provider(None, None);
        config.model_path = Some(missing.to_string_lossy().into_owned());

        assert!(matches!(
            model_spec(&models, "mine", &config),
            Err(SttError::MissingModelFile { .. })
        ));

        fs::write(&missing, b"GGUF").unwrap();
        let spec = model_spec(&models, "mine", &config).unwrap();
        assert_eq!(spec.path, missing);
        assert!(spec.catalog.is_none());
        assert!(spec.verified_sha256.is_none());
    }

    #[test]
    fn device_setting_maps_to_a_backend() {
        assert_eq!(backend(SttDevice::Auto), Backend::Auto);
        assert_eq!(backend(SttDevice::Cpu), Backend::Cpu);
        #[cfg(target_os = "macos")]
        assert_eq!(backend(SttDevice::Gpu), Backend::Metal);
        #[cfg(windows)]
        assert_eq!(backend(SttDevice::Gpu), Backend::Vulkan);
    }

    /// 첫 실행 안내는 `stt.default` 제공자의 모델을 받는다(onboarding.md 「STT 모델 추천」). 그 모델이 카탈로그의
    /// 기본(D-05)이어야 권장 사양 기기에 whisper-large-v3-turbo 를 추천한다.
    #[test]
    fn default_provider_uses_the_catalog_default_model() {
        let catalog = Catalog::builtin();
        let defaults: Vec<_> = catalog
            .models
            .iter()
            .filter(|m| m.recommended == Some(Recommended::Default))
            .collect();
        assert_eq!(defaults.len(), 1, "catalog has exactly one default model");
        for platform in [
            talkloft_config::Platform::MacOs,
            talkloft_config::Platform::Windows,
        ] {
            let config = crate::settings::LoadedSettings::check(
                talkloft_config::settings::initial_settings(platform),
                platform,
            )
            .unwrap()
            .set;
            let stt = &config.config.stt;
            let model = stt.providers[&stt.default].model.as_deref().unwrap();
            assert_eq!(
                find_model(catalog, model).map(|m| m.id.as_str()),
                Some(defaults[0].id.as_str()),
                "{platform:?}"
            );
        }
    }

    #[test]
    fn unknown_provider_name_is_an_error_before_any_worker_starts() {
        let dir = tempfile::tempdir().unwrap();
        let platform = talkloft_config::Platform::MacOs;
        let config = crate::settings::LoadedSettings::check(
            talkloft_config::settings::initial_settings(platform),
            platform,
        )
        .unwrap()
        .set;
        let engine = EngineSupervisor::new(false);

        let error = load_stt(&engine, &ModelStore::new(dir.path()), &config, "nope").unwrap_err();

        assert!(matches!(error, SttError::UnknownProvider(ref name) if name == "nope"));
        // 기본 설정의 `local`(whisper-large-v3-turbo)은 받지 않았으므로 워커를 띄우기 전에 멈춘다.
        assert!(matches!(
            load_stt(&engine, &ModelStore::new(dir.path()), &config, "local"),
            Err(SttError::NotDownloaded { .. })
        ));
    }
}
