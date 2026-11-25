//! `replay --from stt` 의 재료(core [`SttReplay`]): 보관된 오디오(최근 오디오 보관, [`crate::recent_audio`])와 앱과
//! 같은 STT 경로(D-55). core 는 파일과 STT 엔진을 모르므로(규칙 1) 여기서 만들어 넣는다.
//!
//! - STT 는 변형을 얹은 설정으로 만든 [`Assembly`] 의 경로다: 프로필의 STT 경로 이름(`stt_provider_name`), 칸마다
//!   `stt_timeout`, 언어·용어(`stt_settings`). 원격 먼저인데 이 기기 모델을 쓸 수 없으면 원격만이다(앱의 녹음 시작과
//!   `talkloft eval` 과 같다). 이 기기 모델은 처음 쓸 때 한 번 올린다.
//! - 오디오는 지금 VAD 설정으로 다시 자른다(`retry_last` 와 같은 `ChunkSegmenter`). 플레이그라운드의 녹음(메모리,
//!   D-69 C)도 같은 자르기를 지난다([`VariantStt::segment`]).
//! - 데스크톱 앱(D-69 플레이그라운드)은 이 기기 칸을 [`AssemblySttReplay::with_local`] 로 넣는다 — 앱의 모델 관리
//!   (올라간 모델 하나)를 거쳐 올려야 받아쓰기와 어긋나지 않는다(CLI 는 쓰지 않는다). 약한 조각 문턱 실험은 변형마다
//!   [`SttReplay::prepare`] 로 받는다(CLI 는 늘 `None`, 내장값).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use talkloft_audio::{ChunkSegmenter, SpeechChunk, VadResources};
use talkloft_config::{ConfigSet, Profile};
use talkloft_core::playground::{SttReplay, VariantStt};
use talkloft_core::{AudioChunk, SttChain, SttProvider, SttSettings};
use talkloft_engine::models::ModelStore;
use talkloft_engine::supervisor::EngineSupervisor;

use crate::assembly::{Assembly, SttRoute};
use crate::recent_audio::RecentAudio;
use crate::secrets::Secrets;

/// 이 기기 칸을 올리는 길. STT 경로의 이 기기 제공자 이름을 받는다.
pub type LocalStt = Arc<dyn Fn(&str) -> Result<Arc<dyn SttProvider>, String> + Send + Sync>;

/// 데이터 폴더 하나의 보관 오디오와 그 폴더의 모델로 STT 를 만든다.
pub struct AssemblySttReplay {
    audio: RecentAudio,
    models: ModelStore,
    engine: EngineSupervisor,
    vad: VadResources,
    secrets: Secrets,
    local: Option<LocalStt>,
}

impl AssemblySttReplay {
    pub fn new(
        data_dir: &Path,
        secrets: Secrets,
        engine: EngineSupervisor,
        vad: VadResources,
    ) -> Self {
        Self {
            audio: RecentAudio::in_data_dir(data_dir),
            models: ModelStore::new(data_dir),
            engine,
            vad,
            secrets,
            local: None,
        }
    }

    /// 이 기기 칸을 `engine` 으로 직접 올리지 않고 `local` 로 얻는다(앱의 모델 관리).
    pub fn with_local(mut self, local: LocalStt) -> Self {
        self.local = Some(local);
        self
    }
}

impl SttReplay for AssemblySttReplay {
    fn prepare(
        &self,
        settings: Arc<ConfigSet>,
        weak_min_dbfs: Option<f32>,
    ) -> Result<Arc<dyn VariantStt>, String> {
        let assembly = Assembly::build(settings, &self.secrets).map_err(|e| e.to_string())?;
        Ok(Arc::new(AssemblyStt {
            assembly,
            audio: self.audio.clone(),
            models: self.models.clone(),
            engine: self.engine.clone(),
            vad: self.vad.clone(),
            local: self.local.clone(),
            weak_min_dbfs,
            loaded: Mutex::new(HashMap::new()),
        }))
    }
}

struct AssemblyStt {
    assembly: Assembly,
    audio: RecentAudio,
    models: ModelStore,
    engine: EngineSupervisor,
    vad: VadResources,
    local: Option<LocalStt>,
    weak_min_dbfs: Option<f32>,
    /// 올린 이 기기 모델(제공자 이름마다 한 번).
    loaded: Mutex<HashMap<String, Arc<dyn SttProvider>>>,
}

impl AssemblyStt {
    fn local(&self, name: &str) -> Result<Arc<dyn SttProvider>, String> {
        if let Some(local) = &self.local {
            return local(name);
        }
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(stt) = loaded.get(name) {
            return Ok(Arc::clone(stt));
        }
        let stt: Arc<dyn SttProvider> = Arc::new(
            crate::stt::load_stt(&self.engine, &self.models, self.assembly.config(), name)
                .map_err(|e| e.to_string())?,
        );
        loaded.insert(name.to_owned(), Arc::clone(&stt));
        Ok(stt)
    }

    fn usable_local(&self, name: &str) -> bool {
        self.assembly
            .config()
            .config
            .stt
            .providers
            .get(name)
            .is_some_and(|config| crate::stt::model_spec(&self.models, name, config).is_ok())
    }
}

impl VariantStt for AssemblyStt {
    fn stt(&self, profile: Option<&Profile>) -> Result<(Arc<SttChain>, SttSettings), String> {
        let name = self.assembly.stt_provider_name(profile);
        let route = self
            .assembly
            .stt_route(name)
            .ok_or_else(|| format!("STT 경로 `{name}` 를 `stt.providers` 로 풀 수 없다"))?;
        let mut slots: Vec<Arc<dyn SttProvider>> = Vec::with_capacity(2);
        if let Some(remote) = route.remote() {
            slots.push(
                self.assembly
                    .remote_stt(remote)
                    .map_err(|e| e.to_string())?,
            );
        }
        if let Some(local) = route.local() {
            let remote_first = matches!(route, SttRoute::RemoteFirst { .. });
            if !remote_first || self.usable_local(local) {
                slots.push(self.local(local)?);
            } else {
                tracing::info!(provider = local, "local stt unavailable; remote only");
            }
        }
        Ok((
            Arc::new(self.assembly.stt_chain(slots)),
            self.assembly.stt_settings(profile),
        ))
    }

    fn chunks(&self, audio_path: &str) -> Result<Option<Vec<AudioChunk>>, String> {
        let Some(pcm) = self.audio.read(audio_path)? else {
            return Ok(None);
        };
        self.segment(&pcm).map(Some)
    }

    fn segment(&self, pcm: &[f32]) -> Result<Vec<AudioChunk>, String> {
        let mut segmenter =
            ChunkSegmenter::from_config(&self.assembly.config().config.vad, &self.vad)
                .map_err(|e| e.to_string())?;
        if let Some(dbfs) = self.weak_min_dbfs {
            segmenter = segmenter.with_weak_threshold(dbfs);
        }
        let mut chunks = Vec::new();
        let mut emit = |chunk: SpeechChunk| chunks.push(AudioChunk::from(chunk));
        segmenter.push(pcm, &mut emit);
        segmenter.finish(&mut emit);
        Ok(chunks)
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use talkloft_config::{FileKind, Platform, Sources};
    use talkloft_core::{
        CancelToken, ProviderError, SttCapabilities, SttProvider, SttRequest, SttResult,
    };

    use super::*;
    use crate::secrets::MemorySecretStore;

    struct Named(String);

    #[async_trait]
    impl SttProvider for Named {
        fn id(&self) -> &str {
            &self.0
        }

        fn capabilities(&self) -> SttCapabilities {
            SttCapabilities::default()
        }

        async fn transcribe(
            &self,
            _req: SttRequest,
            _cancel: CancelToken,
        ) -> Result<SttResult, ProviderError> {
            Err(ProviderError::Unavailable {
                detail: "test".into(),
            })
        }
    }

    /// 앱이 넣은 이 기기 칸을 쓴다 — 엔진으로 직접 올리지 않는다(받아쓰기의 모델 관리와 어긋나지 않게, D-69).
    #[test]
    fn the_local_slot_comes_from_the_given_loader() {
        let set = ConfigSet::from_sources(
            &Sources::new("/cfg")
                .with(
                    FileKind::Config,
                    "version: 1\nstt:\n  providers:\n    local: { type: transcribe_cpp, model: qwen3-asr-1.7b }\nllm:\n  chain: []\n",
                )
                .with(FileKind::Profiles, "version: 1\nprofiles: []\n")
                .with(FileKind::Dictionary, "version: 1\n"),
            Platform::MacOs,
        )
        .unwrap()
        .value;
        let dir = tempfile::tempdir().unwrap();
        let asked = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&asked);
        let replay = AssemblySttReplay::new(
            dir.path(),
            Secrets::new(Arc::new(MemorySecretStore::new()), |_| None),
            EngineSupervisor::new(false),
            VadResources::default(),
        )
        .with_local(Arc::new(move |name: &str| {
            seen.lock().unwrap().push(name.to_owned());
            Ok(Arc::new(Named(format!("app-{name}"))) as Arc<dyn SttProvider>)
        }));
        let variant = replay.prepare(Arc::new(set), None).unwrap();
        let (chain, _) = variant.stt(None).unwrap();
        assert_eq!(*asked.lock().unwrap(), ["local"]);
        let ids: Vec<&str> = chain.entries().iter().map(|e| e.provider.id()).collect();
        assert_eq!(ids, ["app-local"]);
    }

    /// 화면의 녹음(메모리)도 보관 오디오와 같이 지금 VAD 로 자르고, 그 변형의 약한 조각 문턱을 쓴다(D-69 C). 파일을 쓰지
    /// 않는다.
    #[test]
    fn a_memory_recording_is_cut_with_the_variant_threshold() {
        let set = ConfigSet::from_sources(
            &Sources::new("/cfg")
                .with(
                    FileKind::Config,
                    "version: 1\nvad:\n  backend: earshot\nstt:\n  providers:\n    local: { type: transcribe_cpp, model: qwen3-asr-1.7b }\nllm:\n  chain: []\n",
                )
                .with(FileKind::Profiles, "version: 1\nprofiles: []\n")
                .with(FileKind::Dictionary, "version: 1\n"),
            Platform::MacOs,
        )
        .unwrap()
        .value;
        let set = Arc::new(set);
        let dir = tempfile::tempdir().unwrap();
        let replay = AssemblySttReplay::new(
            dir.path(),
            Secrets::new(Arc::new(MemorySecretStore::new()), |_| None),
            EngineSupervisor::new(false),
            VadResources::default(),
        );
        // 쉼 0.5초, 440 Hz 톤 1.2초(진폭 0.3, 약 -13.5 dBFS), 쉼 0.8초.
        let tone =
            (0..19_200).map(|i| 0.3 * (i as f32 * 440.0 * std::f32::consts::TAU / 16_000.0).sin());
        let pcm: Vec<f32> = std::iter::repeat_n(0.0, 8_000)
            .chain(tone)
            .chain(std::iter::repeat_n(0.0, 12_800))
            .collect();
        let builtin = replay
            .prepare(Arc::clone(&set), None)
            .unwrap()
            .segment(&pcm)
            .unwrap();
        assert_eq!(builtin.len(), 1, "{builtin:?}");
        assert!(builtin[0].weak.is_none());
        let strict = replay
            .prepare(set, Some(-10.0))
            .unwrap()
            .segment(&pcm)
            .unwrap();
        assert!(strict[0].weak.is_some());
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            0,
            "데이터 폴더에 쓰지 않는다"
        );
    }
}
