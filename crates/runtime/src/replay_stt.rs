//! `replay --from stt` 의 재료(core [`SttReplay`]): 보관된 오디오(최근 오디오 보관, [`crate::recent_audio`])와 앱과
//! 같은 STT 경로(D-55). core 는 파일과 STT 엔진을 모르므로(규칙 1) 여기서 만들어 넣는다.
//!
//! - STT 는 변형을 얹은 설정으로 만든 [`Assembly`] 의 경로다: 프로필의 STT 경로 이름(`stt_provider_name`), 칸마다
//!   `stt_timeout`, 언어·용어(`stt_settings`). 원격 먼저인데 이 기기 모델을 쓸 수 없으면 원격만이다(앱의 녹음 시작과
//!   `talkloft eval` 과 같다). 이 기기 모델은 처음 쓸 때 한 번 올린다.
//! - 오디오는 지금 VAD 설정으로 다시 자른다(`retry_last` 와 같은 `ChunkSegmenter`).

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

/// 데이터 폴더 하나의 보관 오디오와 그 폴더의 모델로 STT 를 만든다.
pub struct AssemblySttReplay {
    audio: RecentAudio,
    models: ModelStore,
    engine: EngineSupervisor,
    vad: VadResources,
    secrets: Secrets,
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
        }
    }
}

impl SttReplay for AssemblySttReplay {
    fn prepare(&self, settings: Arc<ConfigSet>) -> Result<Arc<dyn VariantStt>, String> {
        let assembly = Assembly::build(settings, &self.secrets).map_err(|e| e.to_string())?;
        Ok(Arc::new(AssemblyStt {
            assembly,
            audio: self.audio.clone(),
            models: self.models.clone(),
            engine: self.engine.clone(),
            vad: self.vad.clone(),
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
    /// 올린 이 기기 모델(제공자 이름마다 한 번).
    loaded: Mutex<HashMap<String, Arc<dyn SttProvider>>>,
}

impl AssemblyStt {
    fn local(&self, name: &str) -> Result<Arc<dyn SttProvider>, String> {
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
        let mut segmenter =
            ChunkSegmenter::from_config(&self.assembly.config().config.vad, &self.vad)
                .map_err(|e| e.to_string())?;
        let mut chunks = Vec::new();
        let mut emit = |chunk: SpeechChunk| chunks.push(to_core_chunk(chunk));
        segmenter.push(&pcm, &mut emit);
        segmenter.finish(&mut emit);
        Ok(Some(chunks))
    }
}

/// audio 의 조각을 core 의 것으로 옮긴다(audio `ReplaySource` 와 같은 변환).
fn to_core_chunk(chunk: SpeechChunk) -> AudioChunk {
    let end_ms = chunk.start_ms + chunk.duration_ms();
    AudioChunk {
        pcm: chunk.pcm,
        start_ms: chunk.start_ms,
        end_ms,
    }
}
