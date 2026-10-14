//! 실제 VAD 백엔드(Earshot·Silero)가 합성 신호에서 조각을 나누는지 본다.

use std::path::PathBuf;

use talkloft_config::config_file::{VadBackend, VadConfig};

use crate::segment::{ChunkBoundary, ChunkSegmenter, SpeechChunk, STT_SAMPLE_RATE};
use crate::vad::VadResources;

const RATE: f32 = STT_SAMPLE_RATE as f32;

fn samples(ms: u64) -> usize {
    (ms * u64::from(STT_SAMPLE_RATE) / 1000) as usize
}

fn silence(ms: u64) -> Vec<f32> {
    vec![0.0; samples(ms)]
}

fn tone(ms: u64, freq: f32, amplitude: f32) -> Vec<f32> {
    (0..samples(ms))
        .map(|i| amplitude * (2.0 * std::f32::consts::PI * freq * i as f32 / RATE).sin())
        .collect()
}

fn run(backend: VadBackend, resources: &VadResources, signal: &[f32]) -> Vec<SpeechChunk> {
    let config = VadConfig {
        backend,
        ..VadConfig::default()
    };
    let mut seg = ChunkSegmenter::from_config(&config, resources).unwrap();
    let mut out = Vec::new();
    for piece in signal.chunks(480) {
        seg.push(piece, &mut |c| out.push(c));
    }
    seg.finish(&mut |c| out.push(c));
    out
}

fn silero() -> Option<VadResources> {
    std::env::var_os("TALKLOFT_SILERO_MODEL").map(|p| VadResources {
        silero_model: Some(PathBuf::from(p)),
    })
}

/// 16비트 모노 WAV 의 샘플만 읽는다(시험용. 헤더 검사는 하지 않는다).
fn read_wav_i16(path: &std::path::Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap();
    let mut pos = 12;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        if id == b"data" {
            return bytes[pos + 8..pos + 8 + len]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b) as f32 / i16::MAX as f32)
                .collect();
        }
        pos += 8 + len + (len & 1);
    }
    panic!("no data chunk in {}", path.display());
}

// Earshot 은 모델 파일이 없어 CI 에서 돈다. 순수 톤을 말소리로 보는 것은 earshot 1.2.2 의 동작이다 —
// 판을 올려 이 시험이 깨지면 실제 발화 시험(아래 `*_splits_speech_*`)으로 먼저 확인한다.

#[test]
fn earshot_ignores_silence() {
    assert!(run(
        VadBackend::Earshot,
        &VadResources::default(),
        &silence(3000)
    )
    .is_empty());
}

#[test]
fn earshot_splits_tones_at_a_long_pause() {
    let signal = [
        silence(500),
        tone(1200, 440.0, 0.3),
        silence(800),
        tone(1200, 440.0, 0.3),
        silence(800),
    ]
    .concat();
    let chunks = run(VadBackend::Earshot, &VadResources::default(), &signal);
    assert_eq!(chunks.len(), 2, "{chunks:?}");
    assert!(chunks.iter().all(|c| c.boundary == ChunkBoundary::Pause));
    // 두 번째 톤은 2500 ms 에 시작한다.
    assert!(chunks[1].start_ms < 2500 && chunks[1].start_ms + chunks[1].duration_ms() > 3700);
}

#[test]
fn earshot_keeps_a_short_pause_inside_one_chunk() {
    let signal = [
        silence(500),
        tone(1200, 440.0, 0.3),
        silence(250),
        tone(1200, 440.0, 0.3),
        silence(800),
    ]
    .concat();
    let chunks = run(VadBackend::Earshot, &VadResources::default(), &signal);
    assert_eq!(chunks.len(), 1, "{chunks:?}");
}

/// 실제 발화 두 문장을 1초 쉼으로 이은 것. 파일은 저장소에 넣지 않는다(평가 오디오 규칙과 같은 이유).
/// macOS 에서 만드는 법:
///
/// ```sh
/// say -o a.aiff "The quick brown fox jumps over the lazy dog."
/// say -o b.aiff "Pack my box with five dozen liquor jugs."
/// for f in a b; do afconvert -f WAVE -d LEI16@16000 -c 1 $f.aiff $f.wav; done
/// TALKLOFT_SPEECH_DIR=$PWD TALKLOFT_SILERO_MODEL=<silero_vad_v4.onnx> \
///   cargo test -p talkloft-audio -- --ignored splits_speech
/// ```
fn two_sentences() -> Vec<f32> {
    let dir = PathBuf::from(std::env::var_os("TALKLOFT_SPEECH_DIR").expect("TALKLOFT_SPEECH_DIR"));
    [
        silence(300),
        read_wav_i16(&dir.join("a.wav")),
        silence(1000),
        read_wav_i16(&dir.join("b.wav")),
        silence(800),
    ]
    .concat()
}

#[test]
#[ignore = "needs TALKLOFT_SILERO_MODEL and TALKLOFT_SPEECH_DIR"]
fn silero_splits_speech_at_a_pause() {
    let resources = silero().expect("TALKLOFT_SILERO_MODEL");
    let chunks = run(VadBackend::Silero, &resources, &two_sentences());
    assert_eq!(chunks.len(), 2, "{chunks:?}");
}

#[test]
#[ignore = "needs TALKLOFT_SPEECH_DIR"]
fn earshot_splits_speech_at_a_pause() {
    let chunks = run(
        VadBackend::Earshot,
        &VadResources::default(),
        &two_sentences(),
    );
    assert_eq!(chunks.len(), 2, "{chunks:?}");
}
