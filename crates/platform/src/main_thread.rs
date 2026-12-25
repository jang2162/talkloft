//! 메인 스레드 실행을 바깥에서 주입받는 자리.
//!
//! macOS의 약속(promise) 클립보드는 AppKit이 메인 런 루프에서 처리하므로, 게시와 복원을 메인
//! 스레드에서 해야 한다. Handy는 Tauri `AppHandle::run_on_main_thread`를 직접 불렀지만 platform은
//! Tauri에 의존하지 않는다(workspace.md 「가져온 코드 관리」). 데스크톱 앱이 이 trait을 구현해 넘긴다.

/// 메인 스레드에 작업을 넘기는 쪽.
pub trait MainThread: Send + Sync + 'static {
    /// `task`를 메인 스레드에서 실행하도록 넘긴다. 끝날 때까지 기다리지 않아도 된다.
    fn run(&self, task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), MainThreadError>;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("메인 스레드에 작업을 넘기지 못했습니다: {0}")]
pub struct MainThreadError(pub String);
