//! STT 결과 캐시 (evaluation.md 「채점 도구」).
//!
//! 키는 (오디오 해시, 모델, 양자화, VAD 설정·Silero 모델 파일, 언어, 용어 목록)이다. LLM·프롬프트·사전 치환만 바꿔 다시
//! 돌릴 때 STT 를 다시 돌리지 않는다. 값에는 받아쓴 텍스트가 들어가므로 결과 폴더처럼 git 밖(`eval/cache/`)에
//! 두고, 로그에는 키 해시만 남긴다.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use talkloft_core::{
    ChunkTrace, Sensitive, SttProvenance, Transcript, TranscriptStatus, WeakChunk, WeakChunkTrace,
};

use crate::audio::hex;
use crate::error::EvalError;
use crate::ignore::create_ignored_dir;

/// 키나 값의 모양을 바꾸면 올린다. 옛 항목은 다른 키가 돼 저절로 무시된다.
///
/// 7: 조각 나누기가 약한 조각을 STT 에 보내지 않는다(D-67). VAD 설정(`VadKey`)이 같아도 옛 빌드의 전사에는 그 조각의
/// 받아쓰기가 들어 있다.
const CACHE_FORMAT: u32 = 7;

/// 모델 파일 하나를 가리키는 값. 같은 모델이면 같은 전사가 나온다고 보는 범위다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SttModelKey {
    /// 카탈로그 모델 ID, 카탈로그 밖 모델이면 파일 경로.
    pub model: String,
    pub quant: Option<String>,
    /// 파일 내용을 가리키는 값: 검증된 sha256, 없으면 내용을 바꾸면 함께 바뀌는 파일 정보(크기·수정 시각과 Unix 의
    /// ctime·inode). 같은 이름의 다른 파일을 가른다.
    pub fingerprint: Option<String>,
    /// STT 엔진 판(예: `transcribe-cpp 0.3.1 (abc1234)`). 엔진을 올리면 같은 모델이라도 전사가 달라질 수
    /// 있으므로 옛 엔진의 결과를 쓰지 않는다.
    pub engine: Option<String>,
}

/// 조각 나누기 설정(`vad`)과 그 판단에 쓰는 모델 파일. 바꾸면 조각이 달라지고 조각 경계에서 전사가 달라진다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VadKey {
    pub backend: String,
    pub pause_ms: u32,
    pub max_chunk_ms: u32,
    /// Silero 모델 파일 내용의 sha256(`sha256:…`). 같은 설정이라도 모델 파일을 바꾸면 쉼 판단이
    /// 달라진다. Silero 를 쓰지 않거나 파일을 읽지 못하면 `None`.
    pub silero_model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SttCacheKey {
    format: u32,
    pub audio_sha256: String,
    pub model: SttModelKey,
    pub vad: VadKey,
    pub language: Option<String>,
    /// 순서도 키에 든다 — 우선순위 순 목록이라 순서가 바뀌면 엔진에 다른 프롬프트가 간다.
    pub vocabulary: Vec<String>,
    /// 전사를 실제로 처리한 장치(`gpu`·`cpu`). GPU 와 CPU 는 계산 순서가 달라 전사가 다를 수 있다.
    /// 실제 장치는 모델을 올려 전사해야 알 수 있으므로, 넣을 때는 전사 결과의 장치를 쓰고([`SttCache::put`])
    /// 찾을 때는 설정이 허락하는 장치를 차례로 넣어 본다.
    pub device: Option<String>,
}

impl SttCacheKey {
    pub fn new(
        audio_sha256: String,
        model: SttModelKey,
        vad: VadKey,
        language: Option<String>,
        vocabulary: Vec<String>,
    ) -> Self {
        Self {
            format: CACHE_FORMAT,
            audio_sha256,
            model,
            vad,
            language,
            vocabulary,
            device: None,
        }
    }

    pub fn with_device(mut self, device: Option<String>) -> Self {
        self.device = device;
        self
    }

    /// 파일 이름으로 쓰는 해시.
    pub fn digest(&self) -> String {
        // 구조체 필드 순서대로 직렬화되므로 같은 키는 같은 바이트가 된다.
        let bytes = serde_json::to_vec(self).expect("cache key serializes");
        hex(&Sha256::digest(bytes))
    }
}

/// 캐시에 넣는 전사. 끝까지 된(`Complete`) 전사만 넣는다 — 실패는 다음 실행에서 다시 시도한다.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    key: SttCacheKey,
    text: String,
    provider: Option<String>,
    model: Option<String>,
    language: Option<String>,
    revision: Option<String>,
    quant: Option<String>,
    sha256_prefix: Option<String>,
    device: Option<String>,
    /// STT 에 실제로 실은 용어 목록(`Transcript::vocabulary`). 키의 `vocabulary` 는 설정의 것이다.
    vocabulary: Vec<String>,
    /// 제공자가 용어 목록 덤프를 지운 조각 수(`Transcript::vocabulary_echo_chunks`, D-43).
    vocabulary_echo_chunks: u32,
    /// 앞 문맥을 되풀이해 비운 조각 수(`Transcript::context_echo_chunks`, D-61). 이 칸이 없던 항목은 0으로 읽는다.
    #[serde(default)]
    context_echo_chunks: u32,
    audio_ms: u64,
    chunks: Vec<EntryChunk>,
    /// STT 에 보내지 않은 약한 조각(`Transcript::weak_chunks`, D-67).
    #[serde(default)]
    weak_chunks: Vec<EntryWeakChunk>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EntryWeakChunk {
    start_ms: u64,
    end_ms: u64,
    peak_rms_dbfs: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EntryChunk {
    start_ms: u64,
    end_ms: u64,
    context_prompt: Option<String>,
    text: String,
    stt_ms: u64,
    provider: String,
    model: String,
}

/// 캐시에서 꺼낸 전사.
#[derive(Debug, Clone)]
pub struct CachedTranscript {
    pub transcript: Transcript,
    /// 녹음 길이(마지막 조각의 끝). `SessionOutput::audio_ms` 와 같다.
    pub audio_ms: u64,
}

/// `eval/cache/stt/` 아래의 파일 하나가 항목 하나다.
#[derive(Debug, Clone)]
pub struct SttCache {
    root: PathBuf,
    dir: PathBuf,
}

impl SttCache {
    /// `root` 는 `eval/cache` 같은 캐시 폴더다. 처음 쓸 때 만든다.
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            dir: root.join("stt"),
        }
    }

    fn path(&self, key: &SttCacheKey) -> PathBuf {
        self.dir.join(format!("{}.json", key.digest()))
    }

    /// 없거나, 읽을 수 없거나, 저장된 키가 다르면 `None` 이다. 읽기 실패는 다시 전사하면 그만이라
    /// 오류로 멈추지 않는다.
    pub fn get(&self, key: &SttCacheKey) -> Option<CachedTranscript> {
        let path = self.path(key);
        let bytes = std::fs::read(&path).ok()?;
        let entry: Entry = match serde_json::from_slice(&bytes) {
            Ok(entry) => entry,
            Err(error) => {
                // 내용이 든 파일이라 위치만 남긴다.
                tracing::warn!(path = %path.display(), line = error.line(), "unreadable stt cache entry");
                return None;
            }
        };
        (entry.key == *key).then(|| entry.into_cached())
    }

    /// 끝까지 된 전사만 넣는다. 키의 장치는 무시하고 전사를 실제로 처리한 장치(`provenance.device`)로
    /// 넣는다. 임시 파일에 쓰고 이름을 바꿔, 중간에 끊겨도 반쯤 쓴 항목이 남지 않게 한다.
    pub fn put(
        &self,
        key: &SttCacheKey,
        transcript: &Transcript,
        audio_ms: u64,
    ) -> Result<bool, EvalError> {
        if transcript.status != TranscriptStatus::Complete {
            return Ok(false);
        }
        create_ignored_dir(&self.root)?;
        std::fs::create_dir_all(&self.dir).map_err(|e| EvalError::io(&self.dir, e))?;
        let key = key
            .clone()
            .with_device(transcript.provenance.device.clone());
        let entry = Entry::new(key.clone(), transcript, audio_ms);
        let bytes = serde_json::to_vec(&entry).expect("cache entry serializes");
        let path = self.path(&key);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, bytes).map_err(|e| EvalError::io(&tmp, e))?;
        std::fs::rename(&tmp, &path).map_err(|e| EvalError::io(&path, e))?;
        Ok(true)
    }
}

impl Entry {
    fn new(key: SttCacheKey, t: &Transcript, audio_ms: u64) -> Self {
        Self {
            key,
            text: t.text.expose().clone(),
            provider: t.provider.clone(),
            model: t.model.clone(),
            language: t.language.clone(),
            revision: t.provenance.revision.clone(),
            quant: t.provenance.quant.clone(),
            sha256_prefix: t.provenance.sha256_prefix.clone(),
            device: t.provenance.device.clone(),
            vocabulary: t.vocabulary.clone(),
            vocabulary_echo_chunks: t.vocabulary_echo_chunks,
            context_echo_chunks: t.context_echo_chunks,
            audio_ms,
            chunks: t
                .chunks
                .iter()
                .map(|c| EntryChunk {
                    start_ms: c.start_ms,
                    end_ms: c.end_ms,
                    context_prompt: c.context_prompt.as_ref().map(|p| p.expose().clone()),
                    text: c.text.expose().clone(),
                    stt_ms: c.stt_ms,
                    provider: c.provider.clone(),
                    model: c.model.clone(),
                })
                .collect(),
            weak_chunks: t
                .weak_chunks
                .iter()
                .map(|c| EntryWeakChunk {
                    start_ms: c.start_ms,
                    end_ms: c.end_ms,
                    peak_rms_dbfs: c.weak.peak_rms_dbfs,
                })
                .collect(),
        }
    }

    fn into_cached(self) -> CachedTranscript {
        let transcript = Transcript {
            text: Sensitive::new(self.text),
            chunks: self
                .chunks
                .into_iter()
                .map(|c| ChunkTrace {
                    start_ms: c.start_ms,
                    end_ms: c.end_ms,
                    context_prompt: c.context_prompt.map(Sensitive::new),
                    text: Sensitive::new(c.text),
                    stt_ms: c.stt_ms,
                    provider: c.provider,
                    model: c.model,
                })
                .collect(),
            status: TranscriptStatus::Complete,
            provider: self.provider,
            model: self.model,
            language: self.language,
            provenance: SttProvenance {
                revision: self.revision,
                quant: self.quant,
                sha256_prefix: self.sha256_prefix,
                device: self.device,
            },
            vocabulary: self.vocabulary,
            failed_attempts: Vec::new(),
            vocabulary_echo_chunks: self.vocabulary_echo_chunks,
            context_echo_chunks: self.context_echo_chunks,
            weak_chunks: self
                .weak_chunks
                .into_iter()
                .map(|c| WeakChunkTrace {
                    start_ms: c.start_ms,
                    end_ms: c.end_ms,
                    weak: WeakChunk {
                        peak_rms_dbfs: c.peak_rms_dbfs,
                    },
                })
                .collect(),
        };
        CachedTranscript {
            transcript,
            audio_ms: self.audio_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use talkloft_core::FallbackReason;

    use super::*;

    fn key() -> SttCacheKey {
        SttCacheKey::new(
            "ab".repeat(32),
            SttModelKey {
                model: "whisper-small".into(),
                quant: Some("Q8_0".into()),
                fingerprint: Some("sha256:1".into()),
                engine: Some("transcribe-cpp 0.3.1".into()),
            },
            VadKey {
                backend: "silero".into(),
                pause_ms: 400,
                max_chunk_ms: 12_000,
                silero_model: Some("size:1,mtime:1".into()),
            },
            Some("ko".into()),
            vec!["React".into(), "useEffect".into()],
        )
        .with_device(Some("gpu".into()))
    }

    fn transcript(status: TranscriptStatus) -> Transcript {
        Transcript {
            text: Sensitive::from("리액트 훅"),
            chunks: vec![ChunkTrace {
                start_ms: 0,
                end_ms: 900,
                context_prompt: None,
                text: Sensitive::from("리액트 훅"),
                stt_ms: 120,
                provider: "local".into(),
                model: "whisper-small".into(),
            }],
            status,
            provider: Some("local".into()),
            model: Some("whisper-small".into()),
            language: Some("ko".into()),
            provenance: SttProvenance {
                quant: Some("q8_0".into()),
                device: Some("gpu".into()),
                ..SttProvenance::default()
            },
            vocabulary: vec!["React".into()],
            failed_attempts: Vec::new(),
            vocabulary_echo_chunks: 0,
            context_echo_chunks: 0,
            weak_chunks: vec![WeakChunkTrace {
                start_ms: 0,
                end_ms: 810,
                weak: WeakChunk {
                    peak_rms_dbfs: -90.5,
                },
            }],
        }
    }

    #[test]
    fn round_trip_keeps_text_chunks_and_provenance() {
        let dir = tempfile::tempdir().unwrap();
        let cache = SttCache::new(dir.path());
        assert!(cache.get(&key()).is_none());

        assert!(
            cache
                .put(&key(), &transcript(TranscriptStatus::Complete), 900)
                .unwrap()
        );
        let got = cache.get(&key()).unwrap();

        assert_eq!(got.audio_ms, 900);
        let t = got.transcript;
        assert_eq!(t.text.expose(), "리액트 훅");
        assert_eq!(t.status, TranscriptStatus::Complete);
        assert_eq!(t.chunks.len(), 1);
        assert_eq!(t.chunks[0].stt_ms, 120);
        assert_eq!(t.provenance.quant.as_deref(), Some("q8_0"));
        assert_eq!(t.model.as_deref(), Some("whisper-small"));
        // 키의 용어(설정)가 아니라 STT 에 실제로 실은 용어가 돌아온다.
        assert_eq!(t.vocabulary, ["React"]);
        // 약한 조각의 시각·수치가 돌아온다(D-67).
        assert_eq!(t.weak_chunks.len(), 1);
        assert_eq!(t.weak_chunks[0].end_ms, 810);
        assert_eq!(t.weak_chunks[0].weak.peak_rms_dbfs, -90.5);
    }

    #[test]
    fn every_key_part_separates_entries() {
        let dir = tempfile::tempdir().unwrap();
        let cache = SttCache::new(dir.path());
        cache
            .put(&key(), &transcript(TranscriptStatus::Complete), 900)
            .unwrap();

        let variants: Vec<SttCacheKey> = vec![
            SttCacheKey {
                audio_sha256: "cd".repeat(32),
                ..key()
            },
            SttCacheKey {
                model: SttModelKey {
                    model: "whisper-large-v3-turbo".into(),
                    ..key().model
                },
                ..key()
            },
            SttCacheKey {
                model: SttModelKey {
                    quant: Some("F16".into()),
                    ..key().model
                },
                ..key()
            },
            SttCacheKey {
                model: SttModelKey {
                    fingerprint: Some("sha256:2".into()),
                    ..key().model
                },
                ..key()
            },
            SttCacheKey {
                vad: VadKey {
                    pause_ms: 300,
                    ..key().vad
                },
                ..key()
            },
            SttCacheKey {
                vad: VadKey {
                    backend: "earshot".into(),
                    ..key().vad
                },
                ..key()
            },
            SttCacheKey {
                vad: VadKey {
                    max_chunk_ms: 8_000,
                    ..key().vad
                },
                ..key()
            },
            SttCacheKey {
                vad: VadKey {
                    silero_model: Some("size:1,mtime:2".into()),
                    ..key().vad
                },
                ..key()
            },
            SttCacheKey {
                language: None,
                ..key()
            },
            SttCacheKey {
                vocabulary: vec!["useEffect".into(), "React".into()],
                ..key()
            },
            SttCacheKey {
                model: SttModelKey {
                    engine: Some("transcribe-cpp 0.4.0".into()),
                    ..key().model
                },
                ..key()
            },
            key().with_device(Some("cpu".into())),
            key().with_device(None),
        ];
        for variant in variants {
            assert_ne!(variant.digest(), key().digest(), "{variant:?}");
            assert!(cache.get(&variant).is_none(), "{variant:?}");
        }
        assert!(cache.get(&key()).is_some());
    }

    #[test]
    fn entries_are_stored_under_the_device_that_ran_them() {
        let dir = tempfile::tempdir().unwrap();
        let cache = SttCache::new(dir.path());
        let mut on_cpu = transcript(TranscriptStatus::Complete);
        on_cpu.provenance.device = Some("cpu".into());

        // GPU 를 바랐어도 CPU 로 다시 시도해 처리했으면 CPU 항목이다.
        cache.put(&key(), &on_cpu, 900).unwrap();

        assert!(cache.get(&key()).is_none());
        let got = cache.get(&key().with_device(Some("cpu".into()))).unwrap();
        assert_eq!(got.transcript.provenance.device.as_deref(), Some("cpu"));
    }

    #[test]
    fn failed_transcripts_are_not_cached() {
        let dir = tempfile::tempdir().unwrap();
        let cache = SttCache::new(dir.path());
        let failed = transcript(TranscriptStatus::Failed(FallbackReason::NoProviders));

        assert!(!cache.put(&key(), &failed, 900).unwrap());
        assert!(
            !cache
                .put(&key(), &transcript(TranscriptStatus::Cancelled), 900)
                .unwrap()
        );
        assert!(cache.get(&key()).is_none());
    }

    #[test]
    fn broken_or_mismatched_entries_are_misses() {
        let dir = tempfile::tempdir().unwrap();
        let cache = SttCache::new(dir.path());
        cache
            .put(&key(), &transcript(TranscriptStatus::Complete), 900)
            .unwrap();
        let path = cache.path(&key());

        std::fs::write(&path, b"{not json").unwrap();
        assert!(cache.get(&key()).is_none());

        // 같은 파일 이름에 다른 키가 들어 있으면(해시 충돌·손으로 옮긴 파일) 쓰지 않는다.
        let other = SttCacheKey {
            language: None,
            ..key()
        };
        let entry = Entry::new(other, &transcript(TranscriptStatus::Complete), 900);
        std::fs::write(&path, serde_json::to_vec(&entry).unwrap()).unwrap();
        assert!(cache.get(&key()).is_none());
    }

    /// D-61 전에 쓴 항목(`context_echo_chunks` 칸 없음)도 읽고 0으로 본다.
    #[test]
    fn entries_without_context_echo_chunks_still_read() {
        let dir = tempfile::tempdir().unwrap();
        let cache = SttCache::new(dir.path());
        cache
            .put(&key(), &transcript(TranscriptStatus::Complete), 900)
            .unwrap();
        let path = cache.path(&key());
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(
            value
                .as_object_mut()
                .unwrap()
                .remove("context_echo_chunks")
                .is_some()
        );
        std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        let cached = cache.get(&key()).expect("an older entry is still a hit");
        assert_eq!(cached.transcript.context_echo_chunks, 0);
    }
}
