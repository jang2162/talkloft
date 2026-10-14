//! 녹음 세션 하나의 취소 신호 (providers.md 「동시성과 취소」).

use tokio_util::sync::CancellationToken;

/// 세션마다 하나 만들어 STT 큐, LLM 호출, 붙여넣기 대기까지 넘긴다. 복제본은 같은 신호를 본다.
///
/// 제공자 구현은 긴 블로킹 작업(엔진 호출, HTTP 요청)을 이 신호에 연결한다. 블로킹 쪽에서는
/// [`CancelToken::is_cancelled`] 로 폴링하고, async 쪽에서는 [`CancelToken::cancelled`] 를 기다린다.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(CancellationToken);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }

    /// 취소될 때 끝나는 future. 이미 취소됐으면 바로 끝난다.
    pub async fn cancelled(&self) {
        self.0.cancelled().await;
    }

    /// 부모가 취소되면 함께 취소되지만, 자기를 취소해도 부모는 그대로인 토큰.
    pub fn child(&self) -> Self {
        Self(self.0.child_token())
    }
}
