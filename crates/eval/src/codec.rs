//! STT 앞 오디오 코덱 왕복(`talkloft eval --audio-codec`, D-74 「Opus 압축 업로드」 품질 확인).
//!
//! 릴레이 업로드처럼 Opus 로 인코드한 뒤 바로 풀어 STT 에 넣는다. 메모리 안에서만 한다(규칙 4). 인코드 시간은
//! 재지 않는다 — 이 옵션은 손실 압축이 STT 정확도에 주는 영향만 본다.

use std::fmt;
use std::str::FromStr;

use sha2::{Digest, Sha256};
use talkloft_opus::Kbps;

use crate::audio::{EvalAudio, hex};
use crate::error::EvalError;

/// STT 에 넣기 전에 오디오를 거치게 할 코덱.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioCodec {
    /// 그대로(앱의 이 기기·직접 원격 STT 경로).
    #[default]
    Pcm,
    /// 릴레이 업로드와 같은 Opus 틀(16 kHz 모노, `VOIP`, 20 ms, 고정 비트율).
    Opus(Kbps),
}

impl AudioCodec {
    /// 녹음을 이 코덱으로 왕복한다. `Pcm` 이면 그대로 돌려준다.
    ///
    /// 오디오 해시(STT 캐시 키의 오디오 칸)는 원래 해시에 코덱과 인코더 판을 더해 다시 만든다 — 같은 녹음이라도
    /// 코덱이 다르면 STT 입력이 달라 캐시가 갈려야 한다. `Pcm` 은 해시를 바꾸지 않아 지금까지의 캐시를 그대로 쓴다.
    pub fn apply(self, audio: &EvalAudio) -> Result<EvalAudio, EvalError> {
        let Self::Opus(kbps) = self else {
            return Ok(audio.clone());
        };
        let pcm = talkloft_opus::round_trip(&audio.pcm, kbps)
            .map_err(|e| EvalError::Pipeline(format!("오디오 코덱 {self}: {e}")))?;
        Ok(EvalAudio {
            pcm: pcm.into(),
            sha256: coded_hash(&audio.sha256, self, talkloft_opus::ENCODER),
        })
    }

    /// 실행 기록(`summary.md`)에 쓰는 설명. 인코더 판까지 적는다.
    pub fn describe(self) -> String {
        match self {
            Self::Pcm => "pcm (코덱 없음)".to_owned(),
            Self::Opus(kbps) => format!(
                "opus {kbps} kbps ({}, STT 앞에서 인코드 → 디코드)",
                talkloft_opus::ENCODER
            ),
        }
    }
}

/// 코덱을 거친 오디오의 해시: 원래 해시·코덱·인코더 판을 줄바꿈으로 이어 sha256 한다. 인코더 판이 들어야
/// 인코더를 올렸을 때 옛 캐시(다른 STT 입력으로 만든 것)를 꺼내지 않는다.
fn coded_hash(original: &str, codec: AudioCodec, encoder: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(original.as_bytes());
    hasher.update(b"\n");
    hasher.update(codec.to_string().as_bytes());
    hasher.update(b"\n");
    hasher.update(encoder.as_bytes());
    hex(&hasher.finalize())
}

impl fmt::Display for AudioCodec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pcm => f.write_str("pcm"),
            Self::Opus(kbps) => write!(f, "opus:{kbps}"),
        }
    }
}

impl serde::Serialize for AudioCodec {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// `pcm` 또는 `opus:<kbps>`.
impl FromStr for AudioCodec {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s == "pcm" {
            return Ok(Self::Pcm);
        }
        let Some(kbps) = s.strip_prefix("opus:") else {
            return Err(format!("`pcm` 또는 `opus:<kbps>`여야 합니다(`{s}`)"));
        };
        let kbps: u32 = kbps
            .parse()
            .map_err(|_| format!("`opus:` 뒤는 kbps 정수여야 합니다(`{s}`)"))?;
        Kbps::new(kbps).map(Self::Opus).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(samples: usize) -> EvalAudio {
        let pcm: Vec<f32> = (0..samples)
            .map(|i| 0.3 * (i as f32 * 2.0 * std::f32::consts::PI * 220.0 / 16_000.0).sin())
            .collect();
        EvalAudio {
            pcm: pcm.into(),
            sha256: "ab".repeat(32),
        }
    }

    #[test]
    fn parses_pcm_and_opus_bitrates() {
        assert_eq!("pcm".parse::<AudioCodec>(), Ok(AudioCodec::Pcm));
        assert_eq!(
            "opus:24".parse::<AudioCodec>(),
            Ok(AudioCodec::Opus(Kbps::new(24).unwrap()))
        );
        for bad in [
            "", "opus", "opus:", "opus:x", "opus:5", "opus:511", "flac", "OPUS:24",
        ] {
            assert!(bad.parse::<AudioCodec>().is_err(), "{bad}");
        }
        assert_eq!(
            AudioCodec::Opus(Kbps::new(16).unwrap()).to_string(),
            "opus:16"
        );
        assert_eq!(AudioCodec::default(), AudioCodec::Pcm);
    }

    #[test]
    fn pcm_keeps_audio_and_hash() {
        let audio = tone(1_000);
        let out = AudioCodec::Pcm.apply(&audio).unwrap();
        assert_eq!(&*out.pcm, &*audio.pcm);
        assert_eq!(out.sha256, audio.sha256);
    }

    #[test]
    fn opus_changes_samples_keeps_length_and_splits_the_cache_hash() {
        let audio = tone(16_000);
        let a = AudioCodec::Opus(Kbps::new(16).unwrap())
            .apply(&audio)
            .unwrap();
        let b = AudioCodec::Opus(Kbps::new(24).unwrap())
            .apply(&audio)
            .unwrap();
        assert_eq!(a.pcm.len(), audio.pcm.len());
        assert_eq!(a.duration_ms(), audio.duration_ms());
        assert_ne!(&*a.pcm, &*audio.pcm);
        assert_ne!(a.sha256, audio.sha256);
        assert_ne!(a.sha256, b.sha256);
        assert_eq!(a.sha256.len(), 64);
        // 같은 입력·같은 코덱이면 같은 해시(캐시 적중).
        let again = AudioCodec::Opus(Kbps::new(16).unwrap())
            .apply(&audio)
            .unwrap();
        assert_eq!(again.sha256, a.sha256);
        assert_eq!(
            a.sha256,
            coded_hash(
                &audio.sha256,
                AudioCodec::Opus(Kbps::new(16).unwrap()),
                talkloft_opus::ENCODER
            )
        );
    }

    /// 인코더 판을 올리면 같은 녹음·같은 코덱이라도 캐시 키가 갈린다(evaluation.md 「채점 도구」).
    #[test]
    fn encoder_version_splits_the_cache_hash() {
        let codec = AudioCodec::Opus(Kbps::DEFAULT);
        let original = "ab".repeat(32);
        assert_ne!(
            coded_hash(&original, codec, "opus-rs 0.1.42"),
            coded_hash(&original, codec, "opus-rs 0.1.43")
        );
    }
}
