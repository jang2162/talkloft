//! Opus 인코드·디코드와 조각 본문 틀(D-74 「Opus 압축 업로드」). 모양은 docs/guides/design/workspace.md
//! 「2단계에서 더하는 크레이트」의 `talkloft-opus` 절이 원본이다.
//!
//! - 꼴: 16 kHz 모노, `VOIP` 응용, 20 ms 프레임(320 샘플), 고정 비트율(CBR).
//! - 본문: 컨테이너 없이 「길이(2바이트, 큰 끝) + Opus 패킷」을 이어 붙인다.
//! - 지연 맞추기: 인코더 lookahead 만큼 디코드 앞을 버리고, 인코드는 끝에 그만큼 0을 더 넣는다. 그래서 풀어낸
//!   PCM 은 원래 PCM 과 시각이 맞고, 길이는 원래 길이 이상·원래 길이 + 1프레임 미만이다(본문에 원래 길이를 싣지
//!   않는다).
//!
//! 오디오는 메모리에서만 다룬다(규칙 4). 받은 본문은 믿지 않는다 — 틀이 틀리거나 풀어낸 길이가 상한을 넘으면
//! 오류다.

use std::fmt;

/// 입력·출력 샘플레이트. STT 입력(`SttRequest::pcm`)과 같다.
pub const SAMPLE_RATE: u32 = 16_000;
/// 20 ms 프레임의 샘플 수.
pub const FRAME_SAMPLES: usize = 320;
/// 패킷 하나의 상한(RFC 6716 3.2.1). 길이 칸(2바이트)에 들어간다.
pub const MAX_PACKET_BYTES: usize = 1275;
/// 길이 칸의 바이트 수.
const LENGTH_BYTES: usize = 2;

/// 인코더 구현과 판. 평가 STT 캐시 키에 든다 — 인코더를 올리면 출력이 바뀌므로 캐시가 저절로 갈린다. 워크스페이스
/// `opus-rs` 고정 판과 같아야 한다(시험이 `Cargo.lock` 과 견준다).
pub const ENCODER: &str = "opus-rs 0.1.42";

/// 고정 비트율(kbps). Opus 가 받는 6..=510 만 만들 수 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Kbps(u32);

impl Kbps {
    pub const MIN: u32 = 6;
    pub const MAX: u32 = 510;
    /// D-74 의 첫 값. 기본 비트율은 작업 G 의 평가가 정한다.
    pub const DEFAULT: Kbps = Kbps(24);

    pub fn new(kbps: u32) -> Result<Self, OpusError> {
        if (Self::MIN..=Self::MAX).contains(&kbps) {
            Ok(Self(kbps))
        } else {
            Err(OpusError::Bitrate(kbps))
        }
    }

    pub fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Kbps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OpusError {
    #[error("Opus 비트율은 6..=510 kbps여야 합니다({0} kbps)")]
    Bitrate(u32),
    #[error("Opus 인코더: {0}")]
    Encoder(&'static str),
    /// 본문이 길이 칸이나 패킷 중간에서 끊겼다. `offset` 은 그 항목이 시작한 바이트 위치다.
    #[error("Opus 본문이 {offset} 바이트에서 끊겼습니다")]
    Truncated { offset: usize },
    /// 길이 0 이거나 패킷 상한을 넘는 길이 칸.
    #[error("Opus 본문 {offset} 바이트의 패킷 길이 {len}이 틀립니다")]
    PacketLength { offset: usize, len: usize },
    #[error("Opus 본문 {offset} 바이트의 패킷을 풀지 못했습니다: {message}")]
    Decoder {
        offset: usize,
        message: &'static str,
    },
    /// 20 ms 프레임 하나가 아닌 패킷(이 틀은 20 ms 프레임만 싣는다).
    #[error("Opus 본문 {offset} 바이트의 패킷이 20 ms 프레임 하나가 아닙니다({samples} 샘플)")]
    FrameSize { offset: usize, samples: usize },
    /// 풀어낸 PCM 이 부른 쪽이 정한 상한을 넘는다. 작은 본문이 큰 PCM 으로 부풀어 메모리를 채우지 못하게 한다.
    #[error("Opus 본문을 풀면 {limit} 샘플을 넘습니다")]
    TooLong { limit: usize },
}

/// 16 kHz 모노 PCM(-1.0..1.0)을 조각 본문으로 인코드한다. 범위 밖 값은 자르고 NaN 은 0 으로 둔다.
pub fn encode(pcm: &[f32], kbps: Kbps) -> Result<Vec<u8>, OpusError> {
    let mut encoder = new_encoder(kbps)?;
    let lookahead = encoder.lookahead();
    // 끝에 lookahead 만큼 0을 더 넣어 마지막 실제 샘플까지 디코더 출력에 나오게 한다.
    let total = pcm.len() + lookahead;
    let frames = total.div_ceil(FRAME_SAMPLES);
    let mut body = Vec::with_capacity(frames * (LENGTH_BYTES + packet_bytes(kbps)));
    let mut frame = [0.0f32; FRAME_SAMPLES];
    let mut packet = [0u8; MAX_PACKET_BYTES];
    for index in 0..frames {
        let start = index * FRAME_SAMPLES;
        for (i, slot) in frame.iter_mut().enumerate() {
            *slot = pcm.get(start + i).copied().map_or(0.0, sanitize);
        }
        let len = encoder
            .encode(&frame, FRAME_SAMPLES, &mut packet)
            .map_err(OpusError::Encoder)?;
        if len == 0 || len > MAX_PACKET_BYTES {
            return Err(OpusError::Encoder("패킷 길이가 틀립니다"));
        }
        body.extend_from_slice(&(len as u16).to_be_bytes());
        body.extend_from_slice(&packet[..len]);
    }
    Ok(body)
}

/// 조각 본문을 16 kHz 모노 PCM 으로 푼다. 풀어낸 샘플이 `max_samples` 를 넘으면 [`OpusError::TooLong`] 이다.
pub fn decode(body: &[u8], max_samples: usize) -> Result<Vec<f32>, OpusError> {
    let mut decoder = opus_rs::OpusDecoder::new(SAMPLE_RATE as i32, 1)
        .map_err(|message| OpusError::Decoder { offset: 0, message })?;
    // 디코더 출력의 앞 lookahead 샘플은 인코더 지연이라 버린다.
    let mut skip = lookahead();
    let mut pcm = Vec::new();
    let mut frame = [0.0f32; FRAME_SAMPLES];
    let mut offset = 0;
    while offset < body.len() {
        let Some(head) = body.get(offset..offset + LENGTH_BYTES) else {
            return Err(OpusError::Truncated { offset });
        };
        let len = usize::from(u16::from_be_bytes([head[0], head[1]]));
        if len == 0 || len > MAX_PACKET_BYTES {
            return Err(OpusError::PacketLength { offset, len });
        }
        let start = offset + LENGTH_BYTES;
        let Some(packet) = body.get(start..start + len) else {
            return Err(OpusError::Truncated { offset });
        };
        let samples = decoder
            .decode(packet, FRAME_SAMPLES, &mut frame)
            .map_err(|message| OpusError::Decoder { offset, message })?;
        if samples != FRAME_SAMPLES {
            return Err(OpusError::FrameSize { offset, samples });
        }
        let dropped = skip.min(samples);
        skip -= dropped;
        if pcm.len() + samples - dropped > max_samples {
            return Err(OpusError::TooLong { limit: max_samples });
        }
        pcm.extend_from_slice(&frame[dropped..samples]);
        offset = start + len;
    }
    Ok(pcm)
}

/// 인코드한 뒤 바로 풀어 원래 길이로 자른다. 평가(`talkloft eval --audio-codec`)가 STT 앞에서 쓴다.
pub fn round_trip(pcm: &[f32], kbps: Kbps) -> Result<Vec<f32>, OpusError> {
    let body = encode(pcm, kbps)?;
    let mut out = decode(&body, pcm.len() + FRAME_SAMPLES)?;
    out.truncate(pcm.len());
    Ok(out)
}

/// 고정 비트율에서 패킷 하나의 바이트 수(CBR 이라 모든 패킷이 같다). 본문 크기 어림에 쓴다.
pub fn packet_bytes(kbps: Kbps) -> usize {
    (kbps.get() as usize * 1000 / 8 * FRAME_SAMPLES / SAMPLE_RATE as usize).min(MAX_PACKET_BYTES)
}

/// 이 틀(16 kHz, `VOIP`)의 인코더 지연(샘플). 디코드는 인코더 없이 이 값을 알아야 한다.
fn lookahead() -> usize {
    // opus-rs `OpusEncoder::lookahead` 와 같은 식(Fs/400 + Fs/250). 시험이 실제 인코더 값과 견준다.
    (SAMPLE_RATE / 400 + SAMPLE_RATE / 250) as usize
}

fn new_encoder(kbps: Kbps) -> Result<opus_rs::OpusEncoder, OpusError> {
    let mut encoder = opus_rs::OpusEncoder::new(SAMPLE_RATE as i32, 1, opus_rs::Application::Voip)
        .map_err(OpusError::Encoder)?;
    encoder.bitrate_bps = kbps.get() as i32 * 1000;
    encoder.use_cbr = true;
    Ok(encoder)
}

fn sanitize(sample: f32) -> f32 {
    if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests;
