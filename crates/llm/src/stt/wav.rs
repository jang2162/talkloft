//! 조각 오디오를 요청 본문으로. 메모리에서만 만든다 — 결과는 요청 본문이고 파일이 아니다(규칙 4).

/// 16 kHz 모노(providers.md 「STT 제공자」 `SttRequest::pcm`).
pub(crate) const SAMPLE_RATE: u32 = 16_000;

/// 16 kHz 모노 f32 PCM 을 16비트 PCM WAV(헤더 44바이트 + 샘플)로 만든다. 샘플은 [`encode_pcm16`] 과 같다.
pub fn encode_wav(pcm: &[f32]) -> Vec<u8> {
    let data_len = u32::try_from(pcm.len() * 2).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&data_len.saturating_add(36).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt 청크 길이
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // 모노
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // 바이트/초
    out.extend_from_slice(&2u16.to_le_bytes()); // 블록 정렬
    out.extend_from_slice(&16u16.to_le_bytes()); // 비트/샘플
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    push_samples(&mut out, pcm);
    out
}

/// 머리 없는 16비트 리틀 엔디언 PCM(ElevenLabs `pcm_s16le_16`, D-73). 샘플은 `[-1, 1]` 로 자른 뒤 32767 을 곱해
/// 반올림한다.
pub fn encode_pcm16(pcm: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pcm.len() * 2);
    push_samples(&mut out, pcm);
    out
}

fn push_samples(out: &mut Vec<u8>, pcm: &[f32]) {
    for &sample in pcm {
        // NaN 은 `as` 변환에서 0 이 된다.
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_pcm_becomes_the_expected_wav_bytes() {
        let wav = encode_wav(&[0.0, 0.5, -1.0, 1.5]);
        assert_eq!(wav.len(), 44 + 8);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 36 + 8);
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(wav[16..20].try_into().unwrap()), 16);
        assert_eq!(u16::from_le_bytes(wav[20..22].try_into().unwrap()), 1); // PCM
        assert_eq!(u16::from_le_bytes(wav[22..24].try_into().unwrap()), 1); // 모노
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
        assert_eq!(u32::from_le_bytes(wav[28..32].try_into().unwrap()), 32_000);
        assert_eq!(u16::from_le_bytes(wav[32..34].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(wav[34..36].try_into().unwrap()), 16);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 8);
        let samples: Vec<i16> = wav[44..]
            .chunks(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        // 0.5 * 32767 = 16383.5 → 16384, 1.5 는 1 로 잘린다.
        assert_eq!(samples, [0, 16384, -32767, 32767]);
    }

    #[test]
    fn headerless_pcm_is_the_wav_without_its_44_byte_header() {
        let pcm = [0.0, 0.5, -1.0, 1.5, f32::NAN];
        assert_eq!(encode_pcm16(&pcm), encode_wav(&pcm)[44..]);
        assert_eq!(encode_pcm16(&pcm).len(), pcm.len() * 2);
    }
}
