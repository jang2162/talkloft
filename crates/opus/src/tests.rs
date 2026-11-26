use super::*;

/// 말소리 비슷한 합성 신호: 기본 주파수가 천천히 오르내리는 배음 묶음에 음절 같은 4 Hz 포락선을 씌운다.
fn voice(seconds: f32) -> Vec<f32> {
    let n = (seconds * SAMPLE_RATE as f32) as usize;
    let mut phase = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let f0 = 140.0 + 30.0 * (2.0 * std::f32::consts::PI * 0.7 * t).sin();
            phase += 2.0 * std::f32::consts::PI * f0 / SAMPLE_RATE as f32;
            let harmonics: f32 = (1..=8).map(|k| (k as f32 * phase).sin() / k as f32).sum();
            let envelope = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * 4.0 * t).cos();
            0.25 * envelope * harmonics
        })
        .collect()
}

/// 지연 `lag`(디코드 쪽이 늦으면 양수)에서의 SNR(dB).
fn snr_at(original: &[f32], decoded: &[f32], lag: isize) -> f64 {
    let (mut signal, mut noise) = (0f64, 0f64);
    for (i, &a) in original.iter().enumerate() {
        let j = i as isize + lag;
        let b = if j >= 0 {
            decoded.get(j as usize).copied()
        } else {
            None
        };
        let (a, b) = (f64::from(a), f64::from(b.unwrap_or(0.0)));
        signal += a * a;
        noise += (a - b) * (a - b);
    }
    10.0 * (signal / noise.max(1e-12)).log10()
}

fn best_lag(original: &[f32], decoded: &[f32]) -> (isize, f64) {
    (-200..=200)
        .map(|lag| (lag, snr_at(original, decoded, lag)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
}

/// 이 틀을 이 크레이트 코드 없이 읽는다(큰 끝 길이 칸). 틀이 바뀌면 기준 구현 시험이 깨지게 한다.
fn packets(body: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut rest = body;
    while !rest.is_empty() {
        let len = usize::from(u16::from_be_bytes([rest[0], rest[1]]));
        out.push(&rest[2..2 + len]);
        rest = &rest[2 + len..];
    }
    out
}

fn libopus_decode(packets: &[&[u8]]) -> Vec<f32> {
    let mut decoder = opus::Decoder::new(SAMPLE_RATE, opus::Channels::Mono).unwrap();
    let mut out = Vec::new();
    let mut frame = [0.0f32; FRAME_SAMPLES];
    for packet in packets {
        let n = decoder.decode_float(packet, &mut frame, false).unwrap();
        out.extend_from_slice(&frame[..n]);
    }
    out
}

fn kbps(value: u32) -> Kbps {
    Kbps::new(value).unwrap()
}

#[test]
fn decode_skips_exactly_the_encoder_lookahead() {
    let encoder = new_encoder(Kbps::DEFAULT).unwrap();
    assert_eq!(encoder.lookahead(), lookahead());
    assert_eq!(lookahead(), 104);
}

#[test]
fn round_trip_keeps_length_and_time_alignment() {
    let pcm = voice(1.5);
    for value in [16, 24, 32] {
        let out = round_trip(&pcm, kbps(value)).unwrap();
        assert_eq!(out.len(), pcm.len(), "{value} kbps");
        let (lag, snr) = best_lag(&pcm, &out);
        // SILK 는 파형을 그대로 지키는 부호화가 아니라 SNR 이 낮다. 지연을 맞추지 않으면 lag 가 104 근처다.
        assert!(lag.abs() <= 3, "{value} kbps: lag {lag}");
        assert!(snr > 3.0, "{value} kbps: snr {snr:.2} dB");
    }
}

#[test]
fn decoded_length_covers_the_input_within_one_frame() {
    for n in [0, 1, 319, 320, 321, 4_000] {
        let pcm = voice(1.0)[..n].to_vec();
        let body = encode(&pcm, Kbps::DEFAULT).unwrap();
        let out = decode(&body, usize::MAX).unwrap();
        assert!(
            out.len() >= n && out.len() < n + FRAME_SAMPLES,
            "n {n}: {}",
            out.len()
        );
    }
}

#[test]
fn body_is_length_prefixed_cbr_packets() {
    let pcm = voice(1.0);
    let mut sizes = Vec::new();
    for value in [16, 24, 32] {
        let body = encode(&pcm, kbps(value)).unwrap();
        let packets = packets(&body);
        let frames = (pcm.len() + lookahead()).div_ceil(FRAME_SAMPLES);
        assert_eq!(packets.len(), frames, "{value} kbps");
        assert!(packets.iter().all(|p| p.len() == packet_bytes(kbps(value))));
        assert_eq!(body.len(), frames * (2 + packet_bytes(kbps(value))));
        sizes.push(body.len());
    }
    assert!(sizes[0] < sizes[1] && sizes[1] < sizes[2], "{sizes:?}");
    // D-74: 12초 조각은 24 kbps 에서 약 36 KB 다.
    let twelve = 12 * SAMPLE_RATE as usize;
    let frames = (twelve + lookahead()).div_ceil(FRAME_SAMPLES);
    assert_eq!(frames * (2 + packet_bytes(Kbps::DEFAULT)), 37_262);
}

/// 기준 구현(libopus)이 이 크레이트가 만든 패킷을 풀고, 이 크레이트 디코더와 같은 PCM 을 낸다.
#[test]
fn libopus_decodes_our_packets_to_the_same_pcm() {
    let pcm = voice(1.5);
    let body = encode(&pcm, Kbps::DEFAULT).unwrap();
    let reference = libopus_decode(&packets(&body));
    let ours = decode(&body, usize::MAX).unwrap();
    assert_eq!(reference.len(), ours.len() + lookahead());
    let max = reference[lookahead()..]
        .iter()
        .zip(&ours)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(max < 1e-3, "max diff {max}");
}

/// 이 크레이트 디코더가 기준 구현(libopus) 인코더의 패킷을 libopus 와 같게 푼다.
#[test]
fn we_decode_libopus_packets_like_libopus() {
    let pcm = voice(1.5);
    let mut encoder =
        opus::Encoder::new(SAMPLE_RATE, opus::Channels::Mono, opus::Application::Voip).unwrap();
    encoder.set_bitrate(opus::Bitrate::Bits(24_000)).unwrap();
    encoder.set_vbr(false).unwrap();
    let mut body = Vec::new();
    let mut raw = Vec::new();
    let frames = (pcm.len() + lookahead()).div_ceil(FRAME_SAMPLES);
    for index in 0..frames {
        let mut frame = [0.0f32; FRAME_SAMPLES];
        for (i, slot) in frame.iter_mut().enumerate() {
            *slot = pcm.get(index * FRAME_SAMPLES + i).copied().unwrap_or(0.0);
        }
        let packet = encoder.encode_vec_float(&frame, MAX_PACKET_BYTES).unwrap();
        body.extend_from_slice(&(packet.len() as u16).to_be_bytes());
        body.extend_from_slice(&packet);
        raw.push(packet);
    }
    let raw: Vec<&[u8]> = raw.iter().map(Vec::as_slice).collect();
    let reference = libopus_decode(&raw);
    let ours = decode(&body, usize::MAX).unwrap();
    let max = reference[lookahead()..]
        .iter()
        .zip(&ours)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(max < 1e-3, "max diff {max}");
    let (lag, snr) = best_lag(&pcm, &ours);
    assert!(lag.abs() <= 3 && snr > 3.0, "lag {lag}, snr {snr:.2}");
}

#[test]
fn out_of_range_and_nan_samples_do_not_break_encoding() {
    let mut pcm = voice(0.5);
    pcm[100] = f32::NAN;
    pcm[200] = 4.0;
    pcm[300] = f32::NEG_INFINITY;
    let out = round_trip(&pcm, Kbps::DEFAULT).unwrap();
    assert!(out.iter().all(|s| s.is_finite()));
    assert!(sanitize(f32::NAN) == 0.0 && sanitize(4.0) == 1.0 && sanitize(-9.0) == -1.0);
}

#[test]
fn malformed_bodies_are_errors() {
    let good = encode(&voice(0.2), Kbps::DEFAULT).unwrap();
    let first = 2 + packet_bytes(Kbps::DEFAULT);
    assert_eq!(decode(&[], 10).unwrap(), Vec::<f32>::new());
    assert_eq!(
        decode(&good[..first + 1], usize::MAX),
        Err(OpusError::Truncated { offset: first })
    );
    assert_eq!(
        decode(&good[..first + 5], usize::MAX),
        Err(OpusError::Truncated { offset: first })
    );
    assert_eq!(
        decode(&[0, 0, 1], usize::MAX),
        Err(OpusError::PacketLength { offset: 0, len: 0 })
    );
    let too_long = (MAX_PACKET_BYTES as u16 + 1).to_be_bytes();
    assert_eq!(
        decode(&[too_long[0], too_long[1], 0], usize::MAX),
        Err(OpusError::PacketLength {
            offset: 0,
            len: MAX_PACKET_BYTES + 1
        })
    );
    // 40 ms 프레임(SILK WB, TOC config 10)은 이 틀이 싣지 않는다.
    let forty = [0, 3, 10 << 3, 0, 0];
    assert!(matches!(
        decode(&forty, usize::MAX),
        Err(OpusError::FrameSize { .. } | OpusError::Decoder { .. })
    ));
}

#[test]
fn decoded_length_limit_is_enforced() {
    let pcm = voice(1.0);
    let body = encode(&pcm, Kbps::DEFAULT).unwrap();
    let full = decode(&body, usize::MAX).unwrap().len();
    assert_eq!(decode(&body, full).unwrap().len(), full);
    assert_eq!(
        decode(&body, full - 1),
        Err(OpusError::TooLong { limit: full - 1 })
    );
}

/// 받은 본문은 믿지 않는다: 아무 바이트나 넣어도 멈추지 않고 결과나 오류를 낸다.
#[test]
fn random_bodies_never_panic() {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..300 {
        let mut body = Vec::new();
        for _ in 0..(next() % 8) {
            let len = 1 + (next() % 120) as usize;
            body.extend_from_slice(&(len as u16).to_be_bytes());
            body.extend((0..len).map(|_| next() as u8));
        }
        let _ = decode(&body, 64 * FRAME_SAMPLES);
    }
}

#[test]
fn bitrate_bounds() {
    assert_eq!(Kbps::new(5), Err(OpusError::Bitrate(5)));
    assert_eq!(Kbps::new(511), Err(OpusError::Bitrate(511)));
    assert_eq!(Kbps::new(6).unwrap().get(), 6);
    assert_eq!(Kbps::new(510).unwrap().get(), 510);
    assert_eq!(Kbps::DEFAULT.get(), 24);
    assert_eq!(packet_bytes(Kbps::DEFAULT), 60);
}

/// [`ENCODER`] 는 평가 캐시 키에 들므로 실제로 링크한 판과 같아야 한다.
#[test]
fn encoder_label_matches_the_locked_version() {
    let lock =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock")).unwrap();
    let version = lock
        .split("[[package]]")
        .find(|p| p.contains("\nname = \"opus-rs\"\n"))
        .and_then(|p| p.lines().find_map(|l| l.strip_prefix("version = \"")))
        .and_then(|v| v.strip_suffix('"'))
        .expect("opus-rs in Cargo.lock");
    assert_eq!(ENCODER, format!("opus-rs {version}"));
}
