//! 첫 실행 안내 3단계의 음량 확인. 녹음 하나를 열어 음량만 보내고, 조각은 버린다(오디오는 메모리에만 있다, 규칙 4).
//!
//! macOS 는 마이크를 처음 열 때 시스템 권한 창이 뜬다 — 2단계의 마이크 권한 요청도 이 길을 쓴다.

use std::sync::{Arc, Mutex, PoisonError};

use talkloft_audio::{LevelCallback, RecordingSource};
use talkloft_core::AudioSource;
use talkloft_runtime::Runtime;

use super::ports::audio_not_started;
use crate::commands::CommandError;

pub struct LevelPreview {
    source: Arc<RecordingSource>,
}

impl LevelPreview {
    pub fn start(runtime: &Runtime, levels: LevelCallback) -> Result<Self, CommandError> {
        let capture = runtime
            .open_capture(Some(levels))
            .map_err(microphone_error)?;
        let (source, _) = RecordingSource::start(&capture).map_err(microphone_error)?;
        let source = Arc::new(source);
        let drain = Arc::clone(&source);
        // 조각을 꺼내 버린다. 꺼내지 않으면 채널에 쌓인다. `stop` 뒤 `None` 으로 끝난다.
        tauri::async_runtime::spawn(
            async move { while let Ok(Some(_)) = drain.next_chunk().await {} },
        );
        Ok(Self { source })
    }
}

/// 받아쓰기 알림과 같은 까닭으로 나눈다. 오류 문장은 로그에만 간다.
fn microphone_error(error: talkloft_audio::AudioError) -> CommandError {
    let not_started = audio_not_started(error);
    CommandError::Microphone {
        reason: not_started.reason,
    }
    .logged(not_started.detail)
}

impl Drop for LevelPreview {
    fn drop(&mut self) {
        self.source.stop();
    }
}

/// 열린 음량 확인을 닫는다(없으면 아무 일도 하지 않는다). 받아쓰기 녹음이 마이크를 열기 전(`SystemRecorder::start`)과
/// 화면이 닫을 때(`stop_level_preview`) 부른다. 닫는 동안(정상 수 ms, 장치가 빠졌으면 최대 2초) 기다린다.
pub fn close<T>(slot: &Mutex<Option<T>>) {
    let open = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
    drop(open);
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    struct Opened(Arc<AtomicBool>);

    impl Drop for Opened {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// 닫기는 쥔 음량 확인을 버려 스트림을 멈추고(`Drop`) 자리를 비운다. 빈 자리를 닫아도 된다.
    #[test]
    fn closing_drops_the_open_preview_and_empties_the_slot() {
        let closed = Arc::new(AtomicBool::new(false));
        let slot = Mutex::new(Some(Opened(Arc::clone(&closed))));
        close(&slot);
        assert!(closed.load(Ordering::SeqCst));
        assert!(slot.lock().unwrap().is_none());
        close(&slot);
        assert!(slot.lock().unwrap().is_none());
    }
}
