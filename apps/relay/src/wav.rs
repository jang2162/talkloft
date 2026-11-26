//! 게이트웨이 STT(`/v1/audio/transcriptions`)가 받는 WAV 를 PCM 으로 푼다. 받는 것은 앱의 `openai_compatible` STT 가
//! 보내는 꼴(`talkloft_llm::encode_wav`: 16 kHz·모노·16비트 PCM)뿐이다 — 업스트림 제공자 코드는 16 kHz PCM 을 받으므로
//! 릴레이가 다른 표본율을 바꾸지 않는다. 오디오는 메모리에서만 지난다.

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WavError {
    #[error("not a RIFF/WAVE file")]
    NotWave,
    #[error("only 16 kHz mono 16-bit PCM WAV is accepted")]
    Format,
    #[error("the WAV file has no data chunk")]
    NoData,
}

const SAMPLE_RATE: u32 = 16_000;

pub fn decode(bytes: &[u8]) -> Result<Vec<f32>, WavError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError::NotWave);
    }
    let mut offset = 12;
    let mut format_ok = false;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let len =
            u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().expect("4 bytes")) as usize;
        let start = offset + 8;
        let end = start.saturating_add(len).min(bytes.len());
        let body = &bytes[start..end];
        match id {
            b"fmt " => {
                if body.len() < 16 {
                    return Err(WavError::Format);
                }
                let tag = u16::from_le_bytes([body[0], body[1]]);
                let channels = u16::from_le_bytes([body[2], body[3]]);
                let rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
                let bits = u16::from_le_bytes([body[14], body[15]]);
                format_ok = tag == 1 && channels == 1 && rate == SAMPLE_RATE && bits == 16;
                if !format_ok {
                    return Err(WavError::Format);
                }
            }
            b"data" => {
                if !format_ok {
                    return Err(WavError::Format);
                }
                return Ok(body
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                    .collect());
            }
            _ => {}
        }
        // 조각 길이가 홀수면 채움 바이트 하나가 붙는다.
        offset = start.saturating_add(len).saturating_add(len & 1);
    }
    Err(WavError::NoData)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_apps_wav_decodes_back_to_its_samples() {
        let pcm: Vec<f32> = (0..1600).map(|i| ((i % 64) as f32 - 32.0) / 64.0).collect();
        let wav = talkloft_llm::encode_wav(&pcm);
        let back = decode(&wav).unwrap();
        assert_eq!(back.len(), pcm.len());
        for (a, b) in pcm.iter().zip(&back) {
            assert!((a - b).abs() < 1.0 / 16_000.0, "{a} {b}");
        }
    }

    #[test]
    fn other_formats_are_refused() {
        assert_eq!(decode(b"not a wav file at all"), Err(WavError::NotWave));
        let mut wav = talkloft_llm::encode_wav(&[0.0; 16]);
        // 표본율을 44.1 kHz 로 바꾼다.
        wav[24..28].copy_from_slice(&44_100u32.to_le_bytes());
        assert_eq!(decode(&wav), Err(WavError::Format));
    }
}
