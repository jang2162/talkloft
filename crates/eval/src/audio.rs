//! 평가 오디오(WAV) 읽기. 형식은 evaluation.md 「녹음 방법」의 16 kHz 모노 16비트 PCM 하나뿐이다.
//!
//! 읽기만 한다. 오디오를 디스크에 새로 쓰지 않는다(규칙 4).

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::error::EvalError;

/// STT 입력과 같은 샘플레이트(`SttRequest::pcm`).
pub const SAMPLE_RATE: u32 = 16_000;

/// 발화 하나의 녹음.
#[derive(Clone)]
pub struct EvalAudio {
    /// 16 kHz mono, -1.0..1.0.
    pub pcm: Arc<[f32]>,
    /// 파일 바이트 전체의 sha256(소문자 16진수). STT 캐시 키의 오디오 해시다.
    pub sha256: String,
}

// 오디오는 어떤 로그에도 남기지 않는다(규칙 3).
impl fmt::Debug for EvalAudio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EvalAudio")
            .field("samples", &self.pcm.len())
            .field("sha256", &self.sha256)
            .finish()
    }
}

impl EvalAudio {
    pub fn duration_ms(&self) -> u64 {
        samples_to_ms(self.pcm.len() as u64)
    }
}

pub(crate) fn samples_to_ms(samples: u64) -> u64 {
    samples * 1000 / u64::from(SAMPLE_RATE)
}

/// WAV 파일을 읽는다. 형식이 다르면 변환하지 않고 거부한다 — 리샘플링을 여기서 하면 앱과 다른 경로가
/// 생긴다. 다른 형식으로 녹음했으면 변환 스크립트로 맞춘다(evaluation.md 「녹음 방법」).
pub fn read_wav(path: &Path) -> Result<EvalAudio, EvalError> {
    let bytes = std::fs::read(path).map_err(|e| EvalError::io(path, e))?;
    let sha256 = hex(&Sha256::digest(&bytes));
    let reader =
        hound::WavReader::new(std::io::Cursor::new(&bytes)).map_err(|e| EvalError::Audio {
            path: path.to_path_buf(),
            message: e.to_string(),
        })?;
    let spec = reader.spec();
    if spec.sample_rate != SAMPLE_RATE
        || spec.channels != 1
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
    {
        return Err(EvalError::Audio {
            path: path.to_path_buf(),
            message: format!(
                "16 kHz 모노 16비트 PCM 이어야 한다(이 파일: {} Hz, {}채널, {}비트 {:?})",
                spec.sample_rate, spec.channels, spec.bits_per_sample, spec.sample_format
            ),
        });
    }
    let pcm = reader
        .into_samples::<i16>()
        .map(|s| s.map(|s| f32::from(s) / 32_768.0))
        .collect::<Result<Vec<f32>, _>>()
        .map_err(|e| EvalError::Audio {
            path: path.to_path_buf(),
            message: e.to_string(),
        })?;
    Ok(EvalAudio {
        pcm: pcm.into(),
        sha256,
    })
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[cfg(test)]
pub(crate) fn write_test_wav(path: &Path, spec: hound::WavSpec, samples: &[i16]) {
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    for &s in samples {
        writer.write_sample(s).unwrap();
    }
    writer.finalize().unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(sample_rate: u32, channels: u16) -> hound::WavSpec {
        hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        }
    }

    #[test]
    fn reads_16k_mono_pcm_and_hashes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write_test_wav(&path, spec(16_000, 1), &[0, 16_384, -32_768, 32_767]);

        let audio = read_wav(&path).unwrap();

        assert_eq!(&*audio.pcm, &[0.0, 0.5, -1.0, 32_767.0 / 32_768.0]);
        let expected = hex(&Sha256::digest(std::fs::read(&path).unwrap()));
        assert_eq!(audio.sha256, expected);
        assert_eq!(audio.sha256.len(), 64);
    }

    #[test]
    fn other_formats_are_refused_with_the_file_name() {
        let dir = tempfile::tempdir().unwrap();
        for (name, spec) in [
            ("48k.wav", spec(48_000, 1)),
            ("stereo.wav", spec(16_000, 2)),
        ] {
            let path = dir.path().join(name);
            write_test_wav(&path, spec, &[0, 0]);
            let error = read_wav(&path).unwrap_err();
            assert!(matches!(error, EvalError::Audio { .. }), "{error:?}");
            assert!(error.to_string().contains(name), "{error}");
        }
        let missing = read_wav(&dir.path().join("none.wav")).unwrap_err();
        assert!(matches!(missing, EvalError::Io { .. }));
    }

    #[test]
    fn duration_from_sample_count() {
        let audio = EvalAudio {
            pcm: vec![0.0; 24_000].into(),
            sha256: String::new(),
        };
        assert_eq!(audio.duration_ms(), 1_500);
    }
}
