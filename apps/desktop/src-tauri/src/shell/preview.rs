//! 첫 실행 안내 3단계의 음량 확인. 녹음 하나를 열어 음량만 보내고, 조각은 버린다(오디오는 메모리에만 있다, 규칙 4).
//!
//! macOS 는 마이크를 처음 열 때 시스템 권한 창이 뜬다 — 2단계의 마이크 권한 요청도 이 길을 쓴다.

use std::sync::Arc;

use talkloft_audio::{LevelCallback, RecordingSource};
use talkloft_core::AudioSource;
use talkloft_runtime::Runtime;

pub struct LevelPreview {
    source: Arc<RecordingSource>,
}

impl LevelPreview {
    pub fn start(runtime: &Runtime, levels: LevelCallback) -> Result<Self, String> {
        let capture = runtime
            .open_capture(Some(levels))
            .map_err(|e| e.to_string())?;
        let (source, _) = RecordingSource::start(&capture).map_err(|e| e.to_string())?;
        let source = Arc::new(source);
        let drain = Arc::clone(&source);
        // 조각을 꺼내 버린다. 꺼내지 않으면 채널에 쌓인다. `stop` 뒤 `None` 으로 끝난다.
        tauri::async_runtime::spawn(
            async move { while let Ok(Some(_)) = drain.next_chunk().await {} },
        );
        Ok(Self { source })
    }
}

impl Drop for LevelPreview {
    fn drop(&mut self) {
        self.source.stop();
    }
}
