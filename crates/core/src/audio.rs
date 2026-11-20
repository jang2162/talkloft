//! 오디오 입력 trait. 구현은 `talkloft-audio`(cpal 녹음 + VAD)와 평가 실행기(WAV 재생)가 한다.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;

/// 녹음 한 번. VAD 로 자른 조각을 녹음 순서대로 낸다.
///
/// 객체 하나가 녹음 하나다. 녹음을 시작하는 쪽이 새로 만들어 [`crate::RecordingSession`] 에 넘긴다.
/// 메서드가 `&self` 인 것은 세션이 [`AudioSource::next_chunk`] 를 기다리는 동안 다른 작업에서
/// [`AudioSource::stop`] 을 부를 수 있어야 해서다. 구현은 내부 가변성(채널 등)으로 처리한다.
#[async_trait]
pub trait AudioSource: Send + Sync {
    /// 녹음에 쓰는 입력 장치 이름(`utterance.input_device`). 모르면 `None`.
    fn input_device(&self) -> Option<String>;

    /// 다음 조각. [`AudioSource::stop`] 뒤에는 아직 자르지 않은 꼬리를 마지막 조각으로 내고,
    /// 그 다음부터 `Ok(None)` 을 낸다.
    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError>;

    /// 키를 뗐거나 취소됐다. 녹음을 멈춘다. 여러 번 불러도 된다.
    fn stop(&self);
}

/// VAD 조각 하나. 시각은 녹음 시작부터 잰 밀리초다.
#[derive(Clone)]
pub struct AudioChunk {
    /// 16 kHz mono.
    pub pcm: Arc<[f32]>,
    pub start_ms: u64,
    pub end_ms: u64,
    /// 조각 나누기가 말소리가 아니라고 본 약한 조각이면 그 판정(D-67). 전사기는 이런 조각을 STT 에 보내지 않고
    /// 트레이스에 수치만 남긴다.
    pub weak: Option<WeakChunk>,
}

/// 약한 조각 판정(D-67): 조각의 가장 큰 30 ms RMS 가 -60 dBFS 미만이라 말소리로 보지 않는다. 판정과 기준값은 조각을
/// 내는 쪽(`talkloft-audio` 의 `ChunkSegmenter`)에 있다. 오디오 내용은 없고 수치만 있다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeakChunk {
    /// 조각을 30 ms 창으로 나눈 RMS 중 가장 큰 값(dBFS, 전부 0 이면 -200).
    pub peak_rms_dbfs: f32,
}

impl WeakChunk {
    /// 트레이스·평가 기록의 까닭 이름. 기준은 음량 하나다(D-67).
    pub const REASON: &'static str = "quiet";
}

// 오디오는 어떤 로그에도 남기지 않는다(규칙 3).
impl fmt::Debug for AudioChunk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioChunk")
            .field("pcm_samples", &self.pcm.len())
            .field("start_ms", &self.start_ms)
            .field("end_ms", &self.end_ms)
            .field("weak", &self.weak)
            .finish()
    }
}

/// 오디오 입력 실패. 설명에는 장치 이름·OS 오류 코드 같은 메타데이터만 넣는다.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AudioError {
    /// 장치가 없거나 열 수 없다(권한 거부 포함).
    #[error("audio device unavailable: {0}")]
    Device(String),
    /// 녹음 중 스트림이 끊겼다.
    #[error("audio stream failed: {0}")]
    Stream(String),
}
